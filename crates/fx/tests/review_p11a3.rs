//! Tests of the review of phase 11, attempt 3 (`docs/reviews/phase-11-attempt-3.md`), taken
//! over from `review-tests/phase-11-attempt-3.rs`: the controller of `tessera-fx` never waits
//! for user paths (`crates/fx/src/offload.rs`), against the public API, and the corrections of
//! P11v3-N1 (requests that name packages wait for the scan they start) and P11v3-N2 (the start
//! does not scan on the caller).
//!
//! ```text
//! cargo +1.97.0 test -p tessera-fx --test review_p11a3 -- --include-ignored --nocapture --test-threads 1
//! ```
//!
//! The `#[ignore]`d tests use an unreachable network path from the documentation range
//! (RFC 5737, `\\192.0.2.1\share`) and wait for its timeout (about 21 s), or measure this
//! machine. No Tessera program, no pipe (the controller runs in-process, requests go through its
//! channel), no device.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::print_stdout,
    clippy::too_many_lines,
    clippy::cast_precision_loss
)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use tessera_core::{MonitorInfo, Rect};
use tessera_fx::audio::SharedAudio;
use tessera_fx::control::{ConfigLoader, ControlEvent, Controller, Platform};
use tessera_fx::package::{Origin, SearchDir};
use tessera_fx::plan::{RenderPlan, SharedTelemetry, WindowConfig};
use tessera_fx::service::{Input, SearchFn, Service};
use tessera_ipc::{FxRequest, Response};
use tokio::sync::{broadcast, oneshot};

const SHADER: &str = "float4 main(float4 p : SV_Position, float2 uv : TEXCOORD0) : SV_Target { return 1; }";

#[derive(Default, Clone)]
struct Recorder(Arc<Mutex<Vec<RenderPlan>>>);

impl Platform for Recorder {
    fn plan(&mut self, plan: RenderPlan) {
        self.0.lock().unwrap().push(plan);
    }
    fn windows(&mut self, _: WindowConfig) {}
    fn audio(&mut self, _: bool) {}
}

fn monitor() -> MonitorInfo {
    MonitorInfo {
        id: "M".into(),
        name: "M".into(),
        serial: String::new(),
        rect: Rect::new(0, 0, 1920, 1080),
        work_area: Rect::new(0, 0, 1920, 1040),
        dpi: 96,
        primary: true,
    }
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tessera-review-p11a3-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Search directories: `root/wallpapers` and `root/effects`, plus the extra wallpaper
/// directories of the configuration (as the standard search does).
fn search_in(root: PathBuf) -> SearchFn {
    Arc::new(move |kind, extra| {
        let mut dirs = vec![SearchDir { path: root.join(kind.dir_name()), origin: Origin::User }];
        dirs.extend(extra.iter().map(|p| SearchDir { path: p.clone(), origin: Origin::User }));
        dirs
    })
}

fn loaded(text: &str) -> Box<tessera_config::LoadedConfig> {
    let user = PathBuf::from("tessera.toml");
    Box::new(tessera_config::LoadedConfig {
        config: tessera_config::parse_str(text, "t").unwrap(),
        path: user.clone(),
        user_file_exists: true,
        files: vec![user.clone()],
        sources: tessera_config::Sources { machine_defaults: None, user, policy: None },
        locked_keys: Vec::new(),
        appended_keys: Vec::new(),
        warnings: Vec::new(),
    })
}

/// The controller on its own thread, like `tessera-fx` runs it.
fn spawn(
    config: &str,
    search: SearchFn,
    loader: ConfigLoader,
) -> (Sender<ControlEvent>, std::thread::JoinHandle<()>, Recorder) {
    let cfg = tessera_config::parse_str(config, "test").unwrap();
    let service = Service::new(&cfg, "tessera.toml".into(), None, search);
    let (tx, rx) = crossbeam_channel::unbounded();
    let (ntx, _) = broadcast::channel(16);
    let recorder = Recorder::default();
    let ctl = Controller::new(
        service,
        rx,
        tx.clone(),
        recorder.clone(),
        ntx,
        SharedTelemetry::default(),
        SharedAudio::default(),
        loader,
    );
    let handle = std::thread::spawn(move || ctl.run());
    tx.send(ControlEvent::Input(Input::Monitors(vec![monitor()]))).unwrap();
    (tx, handle, recorder)
}

/// A request through the controller's channel and how long the answer took.
fn ask(tx: &Sender<ControlEvent>, request: FxRequest) -> (Response, Duration) {
    let (reply, answer) = oneshot::channel();
    let t = Instant::now();
    tx.send(ControlEvent::Request(request, reply)).unwrap();
    let response = answer.blocking_recv().unwrap();
    (response, t.elapsed())
}

fn status(tx: &Sender<ControlEvent>) -> (serde_json::Value, Duration) {
    match ask(tx, FxRequest::Status) {
        (Response::Json { value }, d) => (value, d),
        (other, _) => panic!("{other:?}"),
    }
}

/// Asks for the status every 50 ms for `span` and returns the slowest answer.
fn slowest_answer(tx: &Sender<ControlEvent>, span: Duration) -> Duration {
    let until = Instant::now() + span;
    let mut slowest = Duration::ZERO;
    while Instant::now() < until {
        slowest = slowest.max(status(tx).1);
        std::thread::sleep(Duration::from_millis(50));
    }
    slowest
}

fn write_package(root: &Path, name: &str) {
    let dir = root.join("wallpapers").join(name);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("wallpaper.toml"), format!("description = \"{name}\"\n")).unwrap();
    std::fs::write(dir.join("shader.hlsl"), SHADER).unwrap();
}

// ---------------------------------------------------------------------------------------------
// Ordering and shutdown (no network)
// ---------------------------------------------------------------------------------------------

/// Configuration reloads: changes that come while a slow load runs make exactly one more load,
/// and the last configuration applied is the newest; a request is answered at once meanwhile.
#[test]
fn ok_reloads_coalesce_and_the_newest_wins() {
    let version = Arc::new(AtomicUsize::new(0));
    let loads = Arc::new(AtomicUsize::new(0));
    let (v, l) = (Arc::clone(&version), Arc::clone(&loads));
    let loader: ConfigLoader = Arc::new(move || {
        let n = l.fetch_add(1, Ordering::SeqCst);
        // The first load reads slowly (a network drive): 1.5 s.
        if n == 0 {
            std::thread::sleep(Duration::from_millis(1500));
        }
        let fps = 20 + v.load(Ordering::SeqCst);
        (loaded(&format!("[wallpaper]\nenabled = true\nfps = {fps}\n")), None)
    });
    let root = temp_dir("order");
    let (tx, handle, _recorder) = spawn("[wallpaper]\nenabled = true\nfps = 20\n", search_in(root.clone()), loader);
    tx.send(ControlEvent::ConfigChanged).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    for k in 1..=5 {
        version.store(k, Ordering::SeqCst);
        tx.send(ControlEvent::ConfigChanged).unwrap();
        let (_, d) = status(&tx);
        assert!(d < Duration::from_millis(200), "a request waited {d:?} for the loader");
    }
    // The newest one arrives.
    let deadline = Instant::now() + Duration::from_secs(10);
    let fps = loop {
        let fps = status(&tx).0["wallpaper"]["fps"].as_u64();
        if fps == Some(25) || Instant::now() > deadline {
            break fps;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let value = status(&tx).0;
    println!("loads: {}, fps now {fps:?}", loads.load(Ordering::SeqCst));
    assert_eq!(fps, Some(25), "the newest configuration is applied last: {}", value["wallpaper"]);
    assert_eq!(loads.load(Ordering::SeqCst), 2, "the changes during the slow load make one more load");
    tx.send(ControlEvent::Shutdown).unwrap();
    handle.join().unwrap();
    let _ = std::fs::remove_dir_all(root);
}

/// Shutting down while the helpers are blocked (a package scan and a configuration load on a
/// drive that is away): the controller stops at once; the helpers end once their call returns
/// and keep nothing alive (their closures are dropped).
#[test]
fn ok_shutdown_does_not_wait_for_blocked_helpers_and_they_end() {
    let root = temp_dir("shutdown");
    let block = Duration::from_millis(1500);
    let scans = Arc::new(AtomicUsize::new(0));
    let s = Arc::clone(&scans);
    let inner = search_in(root.clone());
    let search: SearchFn = Arc::new(move |kind, extra| {
        // The scans of the scanner thread block (the first one runs in `Service::new`).
        if s.fetch_add(1, Ordering::SeqCst) >= 2 {
            std::thread::sleep(block);
        }
        inner(kind, extra)
    });
    let search_probe = Arc::clone(&search);
    let loader_marker = Arc::new(());
    let marker = Arc::clone(&loader_marker);
    let loader: ConfigLoader = Arc::new(move || {
        let _keep = &marker;
        std::thread::sleep(Duration::from_millis(1500));
        (loaded("[wallpaper]\nenabled = true\n"), None)
    });
    let (tx, handle, _recorder) = spawn("[wallpaper]\nenabled = true\n", search, loader);
    tx.send(ControlEvent::ConfigChanged).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    let t = Instant::now();
    tx.send(ControlEvent::Shutdown).unwrap();
    handle.join().unwrap();
    let stopped = t.elapsed();
    println!("controller stopped after {stopped:?}");
    assert!(stopped < Duration::from_millis(300), "the controller waited {stopped:?} for its helpers");
    // The helpers end after their blocked call: nothing holds the closures any more.
    let deadline = Instant::now() + Duration::from_secs(10);
    while (Arc::strong_count(&search_probe) > 1 || Arc::strong_count(&loader_marker) > 1) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    println!(
        "after {:?}: search held {}x, loader held {}x",
        t.elapsed(),
        Arc::strong_count(&search_probe),
        Arc::strong_count(&loader_marker)
    );
    assert_eq!(Arc::strong_count(&search_probe), 1, "the scanner thread did not end");
    assert_eq!(Arc::strong_count(&loader_marker), 1, "the configuration loader thread did not end");
    drop(tx);
    let _ = std::fs::remove_dir_all(root);
}

/// P11v3-N1: `tesserac fx wallpapers` and `tesserac fx wallpaper set` right after a package
/// was installed find it: the controller answers such a request once the package scan it
/// started has arrived (without blocking: other requests are answered meanwhile).
#[test]
fn ok_p11v3_n1_a_package_installed_just_before_is_found() {
    let root = temp_dir("fresh");
    std::fs::create_dir_all(root.join("wallpapers")).unwrap();
    let (tx, handle, recorder) =
        spawn("[wallpaper]\nenabled = true\n", search_in(root.clone()), Arc::new(|| (loaded(""), None)));
    // The first plan comes with the first scan.
    let deadline = Instant::now() + Duration::from_secs(10);
    while recorder.0.lock().unwrap().is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    write_package(&root, "mine");
    let (list, listed_in) = ask(&tx, FxRequest::ListWallpapers);
    let Response::Json { value } = list else { panic!("{list:?}") };
    assert!(value.as_array().unwrap().iter().any(|p| p["name"] == "mine"), "not listed: {value}");
    write_package(&root, "other");
    let (set, set_in) = ask(&tx, FxRequest::SetWallpaper { monitor: None, name: "other".into() });
    println!("listed after {listed_in:?}, set after {set_in:?}: {set:?}");
    assert!(matches!(set, Response::Ok { .. }), "`wallpaper set` right after installing it: {set:?}");
    assert!(listed_in < Duration::from_secs(2) && set_in < Duration::from_secs(2));
    tx.send(ControlEvent::Shutdown).unwrap();
    handle.join().unwrap();
    let _ = std::fs::remove_dir_all(root);
}

/// P11v3-N1 with a package directory on a drive that is away (a scan that blocks): a request
/// that names packages waits at most about 2 s for the scan and is then answered from the last
/// one; a status request is answered at once meanwhile.
#[test]
fn ok_requests_wait_for_a_slow_scan_at_most_two_seconds() {
    let root = temp_dir("slow-scan");
    let scans = Arc::new(AtomicUsize::new(0));
    let s = Arc::clone(&scans);
    let inner = search_in(root.clone());
    let search: SearchFn = Arc::new(move |kind, extra| {
        // The first scan (two kinds) is quick, the later ones block for 8 s.
        if s.fetch_add(1, Ordering::SeqCst) >= 2 {
            std::thread::sleep(Duration::from_secs(8));
        }
        inner(kind, extra)
    });
    let (tx, handle, recorder) = spawn("[wallpaper]\nenabled = true\n", search, Arc::new(|| (loaded(""), None)));
    let deadline = Instant::now() + Duration::from_secs(10);
    while recorder.0.lock().unwrap().is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    let asked = tx.clone();
    let waiting =
        std::thread::spawn(move || ask(&asked, FxRequest::SetWallpaper { monitor: None, name: "plasma".into() }));
    std::thread::sleep(Duration::from_millis(100));
    let (_, status_in) = status(&tx);
    let (set, set_in) = waiting.join().unwrap();
    println!("status during the scan after {status_in:?}; `wallpaper set` after {set_in:?}: {set:?}");
    assert!(status_in < Duration::from_millis(200), "the status waited {status_in:?}");
    assert!(matches!(set, Response::Ok { .. }), "{set:?}");
    assert!(set_in >= Duration::from_millis(1900) && set_in < Duration::from_millis(6000), "{set_in:?}");
    tx.send(ControlEvent::Shutdown).unwrap();
    handle.join().unwrap();
    let _ = std::fs::remove_dir_all(root);
}

/// Idle cost of the helpers: with the scanner, the version helper and the loader started, an
/// idle controller costs no CPU (nothing polls).
#[cfg(windows)]
#[test]
#[ignore = "measures this process's CPU time; run alone"]
fn info_idle_controller_with_helpers_costs_nothing() {
    #[repr(C)]
    struct FileTime(u64);
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> isize;
        fn GetProcessTimes(p: isize, c: *mut FileTime, e: *mut FileTime, k: *mut FileTime, u: *mut FileTime) -> i32;
    }
    fn cpu() -> Duration {
        let (mut c, mut e, mut k, mut u) = (FileTime(0), FileTime(0), FileTime(0), FileTime(0));
        // SAFETY: the pseudo handle of this process and four out-parameters.
        unsafe { GetProcessTimes(GetCurrentProcess(), &raw mut c, &raw mut e, &raw mut k, &raw mut u) };
        Duration::from_nanos((k.0 + u.0) * 100)
    }
    let root = temp_dir("idle");
    let image = root.join("lake.png");
    std::fs::write(&image, b"not really a picture").unwrap();
    let config = format!(
        "[wallpaper]\nenabled = true\ndefault = \"pic\"\n[wallpaper.scenes.pic]\nbackground = {{ image = '{}' }}\n",
        image.display()
    );
    let (tx, handle, _recorder) =
        spawn(&config, search_in(root.clone()), Arc::new(|| (loaded("[wallpaper]\nenabled = true\n"), None)));
    tx.send(ControlEvent::ConfigChanged).unwrap();
    std::thread::sleep(Duration::from_secs(1));
    let before = cpu();
    std::thread::sleep(Duration::from_secs(10));
    let used = cpu() - before;
    println!("idle controller with helpers: {used:?} CPU in 10 s ({:.3} %)", used.as_secs_f64() / 10.0 * 100.0);
    tx.send(ControlEvent::Shutdown).unwrap();
    handle.join().unwrap();
    let _ = std::fs::remove_dir_all(root);
}

// ---------------------------------------------------------------------------------------------
// A real unreachable network path (\\192.0.2.1, RFC 5737)
// ---------------------------------------------------------------------------------------------

/// P11v3-N2: the start does not scan the package directories on its caller (the main thread
/// of `tessera-fx`): `Service::new` reads nothing; the controller scans on the scanner thread
/// and decides the first plan when that scan arrived. Here the scan blocks like a directory on
/// a drive that is away.
#[test]
fn ok_p11v3_n2_the_start_does_not_scan_on_the_caller() {
    let root = temp_dir("start");
    let scans = Arc::new(AtomicUsize::new(0));
    let s = Arc::clone(&scans);
    let inner = search_in(root.clone());
    let search: SearchFn = Arc::new(move |kind, extra| {
        s.fetch_add(1, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(1500));
        inner(kind, extra)
    });
    let t = Instant::now();
    let (tx, handle, recorder) = spawn("[wallpaper]\nenabled = true\n", search, Arc::new(|| (loaded(""), None)));
    let (_, status_in) = status(&tx);
    let started = t.elapsed();
    println!("started and answered after {started:?} (status {status_in:?})");
    assert!(started < Duration::from_millis(500), "the start waited {started:?} for the scan");
    assert!(recorder.0.lock().unwrap().is_empty(), "no plan before the first scan");
    let deadline = Instant::now() + Duration::from_secs(10);
    while recorder.0.lock().unwrap().is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    let plans = recorder.0.lock().unwrap().clone();
    assert!(!plans.is_empty(), "the first scan gives the first plan");
    let names: Vec<String> =
        plans[0].surfaces.iter().filter_map(|s| s.program.as_ref()).map(|p| p.name.clone()).collect();
    assert_eq!(names, ["aurora"], "the first plan knows the packages");
    tx.send(ControlEvent::Shutdown).unwrap();
    handle.join().unwrap();
    let _ = std::fs::remove_dir_all(root);
}

/// P11v3-N2 with a real unreachable path: creating the service with an extra wallpaper
/// directory on a drive that is away returns at once (it used to take the timeout, 21 s).
#[test]
#[ignore = "uses an unreachable network path"]
fn ok_the_start_is_not_held_up_by_an_unreachable_directory() {
    let root = temp_dir("start-unc");
    let config = "[wallpaper]\nenabled = true\ndirectories = ['\\\\192.0.2.1\\share\\wallpapers']\n";
    let cfg = tessera_config::parse_str(config, "test").unwrap();
    let t = Instant::now();
    let service = Service::new(&cfg, "tessera.toml".into(), None, search_in(root.clone()));
    let created = t.elapsed();
    println!("Service::new with an unreachable extra wallpaper directory: {created:?}");
    assert!(created < Duration::from_millis(200), "{created:?}");
    drop(service);
    let _ = std::fs::remove_dir_all(root);
}

/// The controller with a video on an unreachable share, then a reload that adds an unreachable
/// package directory and names an unreachable image (validated with `is_file` on the loader):
/// every status request is answered quickly throughout.
#[test]
#[ignore = "waits for the timeout of an unreachable network path"]
fn ok_the_controller_answers_while_user_paths_are_unreachable() {
    let root = temp_dir("unc");
    let config = "[wallpaper]\nenabled = true\ndefault = \"clip\"\n\
                  [wallpaper.scenes.clip]\nbackground = { video = '\\\\192.0.2.1\\share\\sea.mp4' }\n";
    let user = root.join("tessera.toml");
    std::fs::write(
        &user,
        "[wallpaper]\nenabled = true\ndefault = \"pic\"\ndirectories = ['\\\\192.0.2.1\\share\\wallpapers']\n\
         [wallpaper.scenes.pic]\nbackground = { image = '\\\\192.0.2.1\\share\\lake.png' }\n",
    )
    .unwrap();
    let loaded_at = Arc::new(Mutex::new(None::<Duration>));
    let start = Instant::now();
    let (file, at) = (user.clone(), Arc::clone(&loaded_at));
    let loader: ConfigLoader = Arc::new(move || {
        let (loaded, error) = tessera_config::load_with_fallback(Some(&file));
        *at.lock().unwrap() = Some(start.elapsed());
        (Box::new(loaded), error)
    });
    let (tx, handle, recorder) = spawn(config, search_in(root.clone()), loader);
    // Decisions with the video: the version helper blocks on the share.
    let slowest = slowest_answer(&tx, Duration::from_secs(3));
    println!("video on the share: slowest status answer {slowest:?}");
    assert!(slowest < Duration::from_millis(200), "{slowest:?}");
    // The reload: loader and scanner block on the share.
    tx.send(ControlEvent::ConfigChanged).unwrap();
    let slowest_reload = slowest_answer(&tx, Duration::from_secs(30));
    let loaded = *loaded_at.lock().unwrap();
    let plans = recorder.0.lock().unwrap().len();
    let value = status(&tx).0;
    println!(
        "reload: slowest status answer {slowest_reload:?}; the loader answered after {loaded:?}; {plans} plans; \
         default now {}",
        value["wallpaper"]["monitors"][0]["wallpaper"]
    );
    assert!(slowest_reload < Duration::from_millis(200), "{slowest_reload:?}");
    let t = Instant::now();
    tx.send(ControlEvent::Shutdown).unwrap();
    handle.join().unwrap();
    println!("shutdown took {:?}", t.elapsed());
    let _ = std::fs::remove_dir_all(root);
}
