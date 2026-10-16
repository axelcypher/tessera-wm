//! Tests of the review of phase 11, attempt 4 (`docs/reviews/phase-11-attempt-4.md`), taken
//! over from `review-tests/phase-11-attempt-4.rs`: requests that name packages wait for the scan
//! they start (P11v3-N1), the start scans nothing on its caller (P11v3-N2), and the LEDs do not
//! wait for the package scan when they need no package of the user (P11v4-N1). Against the
//! public API of `tessera-fx`:
//!
//! ```text
//! cargo +1.97.0 test -p tessera-fx --test review_p11a4 -- --include-ignored --nocapture --test-threads 1
//! ```
//!
//! No Tessera program, no pipe (the controller runs in-process, requests go through its channel
//! or `route_request`), no device. The `#[ignore]`d test uses the unreachable documentation
//! address `\\192.0.2.1` (RFC 5737).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::print_stdout,
    clippy::too_many_lines,
    clippy::cast_precision_loss
)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use tessera_core::{MonitorInfo, Rect};
use tessera_fx::audio::SharedAudio;
use tessera_fx::control::{ConfigLoader, ControlEvent, Controller, Platform, route_request, standard_loader};
use tessera_fx::package::{Origin, SearchDir};
use tessera_fx::plan::{CanvasSource, RenderPlan, SharedTelemetry, WindowConfig};
use tessera_fx::service::{Input, SearchFn, Service};
use tessera_ipc::{FxRequest, Reply, Response};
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
    let dir = std::env::temp_dir().join(format!("tessera-review-p11a4-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn search_in(root: PathBuf) -> SearchFn {
    Arc::new(move |kind, extra| {
        let mut dirs = vec![SearchDir { path: root.join(kind.dir_name()), origin: Origin::User }];
        dirs.extend(extra.iter().map(|p| SearchDir { path: p.clone(), origin: Origin::User }));
        dirs
    })
}

/// A search that blocks while `gate` is closed (`true`), after the first `free` calls.
fn gated(inner: SearchFn, gate: Arc<AtomicBool>, free: usize, calls: Arc<AtomicUsize>) -> SearchFn {
    Arc::new(move |kind, extra| {
        if calls.fetch_add(1, Ordering::SeqCst) >= free {
            while gate.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        inner(kind, extra)
    })
}

fn no_loader() -> ConfigLoader {
    Arc::new(|| panic!("no reload in these tests"))
}

fn spawn(config: &str, search: SearchFn) -> (Sender<ControlEvent>, std::thread::JoinHandle<()>, Recorder) {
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
        no_loader(),
    );
    let handle = std::thread::spawn(move || ctl.run());
    tx.send(ControlEvent::Input(Input::Monitors(vec![monitor()]))).unwrap();
    (tx, handle, recorder)
}

fn ask(tx: &Sender<ControlEvent>, request: FxRequest) -> (Result<Response, String>, Duration) {
    let (reply, answer) = oneshot::channel();
    let t = Instant::now();
    tx.send(ControlEvent::Request(request, reply)).unwrap();
    let response = answer.blocking_recv().map_err(|e| e.to_string());
    (response, t.elapsed())
}

fn wait_plan(recorder: &Recorder, within: Duration) -> Option<RenderPlan> {
    let deadline = Instant::now() + within;
    loop {
        if let Some(p) = recorder.0.lock().unwrap().first().cloned() {
            return Some(p);
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn program_names(plan: &RenderPlan) -> Vec<String> {
    plan.surfaces.iter().filter_map(|s| s.program.as_ref()).map(|p| p.name.clone()).collect()
}

fn write_package(root: &Path, name: &str) {
    let dir = root.join("wallpapers").join(name);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("wallpaper.toml"), format!("description = \"{name}\"\n")).unwrap();
    std::fs::write(dir.join("shader.hlsl"), SHADER).unwrap();
}

fn listed(response: &Response, name: &str) -> bool {
    match response {
        Response::Json { value } => value.as_array().unwrap().iter().any(|p| p["name"] == name),
        other => panic!("{other:?}"),
    }
}

/// Several requests that name packages at the same time, while the scan is held up: none is
/// answered before the scan, all are answered together when it arrives (well before the 2 s),
/// a status request is answered at once meanwhile, and the package installed before them is
/// found by every one of them.
#[test]
fn ok_concurrent_requests_wait_for_the_same_scan() {
    let root = temp_dir("concurrent");
    std::fs::create_dir_all(root.join("wallpapers")).unwrap();
    let gate = Arc::new(AtomicBool::new(true));
    let calls = Arc::new(AtomicUsize::new(0));
    // The first scan (two kinds) passes, every later one waits for the gate.
    let search = gated(search_in(root.clone()), Arc::clone(&gate), 2, Arc::clone(&calls));
    let (tx, handle, recorder) = spawn("[wallpaper]\nenabled = true\n", search);
    assert!(wait_plan(&recorder, Duration::from_secs(10)).is_some(), "first plan");
    write_package(&root, "mine");

    let requests = [
        FxRequest::ListWallpapers,
        FxRequest::SetWallpaper { monitor: None, name: "mine".into() },
        FxRequest::ListWallpapers,
        FxRequest::SetWallpaper { monitor: Some(0), name: "mine".into() },
        FxRequest::ListEffects,
        FxRequest::ListWallpapers,
    ];
    let start = Instant::now();
    let askers: Vec<_> = requests
        .into_iter()
        .map(|r| {
            let tx = tx.clone();
            std::thread::spawn(move || {
                let (response, _) = ask(&tx, r.clone());
                (r, response.unwrap(), start.elapsed())
            })
        })
        .collect();
    std::thread::sleep(Duration::from_millis(300));
    let (status, status_in) = ask(&tx, FxRequest::Status);
    assert!(matches!(status, Ok(Response::Json { .. })), "{status:?}");
    assert!(status_in < Duration::from_millis(100), "status waited {status_in:?}");
    let released = start.elapsed();
    gate.store(false, Ordering::SeqCst);
    let mut latest = Duration::ZERO;
    for asker in askers {
        let (request, response, at) = asker.join().unwrap();
        println!("{request:?} answered after {at:?}: {}", format!("{response:?}").chars().take(80).collect::<String>());
        assert!(at >= released, "{request:?} answered before the scan ({at:?} < {released:?})");
        latest = latest.max(at);
        match request {
            FxRequest::ListWallpapers => assert!(listed(&response, "mine"), "{response:?}"),
            FxRequest::SetWallpaper { .. } => assert!(matches!(response, Response::Ok { .. }), "{response:?}"),
            _ => assert!(matches!(response, Response::Json { .. }), "{response:?}"),
        }
    }
    println!(
        "released after {released:?}, last answer after {latest:?}; {} search calls",
        calls.load(Ordering::SeqCst)
    );
    assert!(latest < released + Duration::from_millis(1000), "{latest:?}");
    // The six requests were coalesced into few scans (each scan is two search calls).
    assert!(calls.load(Ordering::SeqCst) <= 2 + 2 * 3, "{} search calls", calls.load(Ordering::SeqCst));
    tx.send(ControlEvent::Shutdown).unwrap();
    handle.join().unwrap();
    let _ = std::fs::remove_dir_all(root);
}

/// Shutting down while requests wait for a scan that blocks: they are answered at once with
/// "shutting down" (through the IPC routing), not after 2 s, and the controller stops at once.
#[test]
fn ok_shutdown_while_requests_wait_for_a_scan() {
    let root = temp_dir("shutdown");
    let gate = Arc::new(AtomicBool::new(true));
    let search = gated(search_in(root.clone()), Arc::clone(&gate), 2, Arc::new(AtomicUsize::new(0)));
    let (tx, handle, recorder) = spawn("[wallpaper]\nenabled = true\n", search);
    assert!(wait_plan(&recorder, Duration::from_secs(10)).is_some(), "first plan");
    let routed = {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
            let t = Instant::now();
            let reply = rt.block_on(route_request(FxRequest::ListWallpapers, tx));
            (reply, t.elapsed())
        })
    };
    let direct = {
        let tx = tx.clone();
        std::thread::spawn(move || ask(&tx, FxRequest::SetWallpaper { monitor: None, name: "plasma".into() }))
    };
    std::thread::sleep(Duration::from_millis(300));
    let t = Instant::now();
    tx.send(ControlEvent::Shutdown).unwrap();
    handle.join().unwrap();
    let stopped = t.elapsed();
    let (reply, routed_in) = routed.join().unwrap();
    let (direct, direct_in) = direct.join().unwrap();
    println!("stopped after {stopped:?}; routed {routed_in:?}: {reply:?}; direct {direct_in:?}: {direct:?}");
    assert!(stopped < Duration::from_millis(200), "{stopped:?}");
    match reply {
        Reply::Response(Response::Error { message, .. }) => assert!(message.contains("shutting down"), "{message}"),
        other => panic!("{other:?}"),
    }
    assert!(routed_in < Duration::from_millis(1500), "{routed_in:?}");
    assert!(direct.is_err(), "the parked reply is dropped: {direct:?}");
    gate.store(false, Ordering::SeqCst);
    let _ = std::fs::remove_dir_all(root);
}

/// The first scan never comes (a package directory on a drive that is away for longer than the
/// test): no plan is emitted (the desktop keeps its wallpaper), status is answered at once, a
/// `wallpaper set` of a built-in and the lists are answered after about 2 s from the built-ins,
/// one after the other (each waits its own 2 s, none longer). When the scan finally comes, the
/// first plan shows what was set meanwhile.
#[test]
fn ok_a_first_scan_that_does_not_come() {
    let root = temp_dir("never");
    let gate = Arc::new(AtomicBool::new(true));
    let search = gated(search_in(root.clone()), Arc::clone(&gate), 0, Arc::new(AtomicUsize::new(0)));
    let (tx, handle, recorder) = spawn("[wallpaper]\nenabled = true\n", search);
    let (status, status_in) = ask(&tx, FxRequest::Status);
    assert!(matches!(status, Ok(Response::Json { .. })), "{status:?}");
    assert!(status_in < Duration::from_millis(100), "{status_in:?}");
    let (set, set_in) = ask(&tx, FxRequest::SetWallpaper { monitor: None, name: "plasma".into() });
    let (list, list_in) = ask(&tx, FxRequest::ListWallpapers);
    let (effects, effects_in) = ask(&tx, FxRequest::ListEffects);
    println!("set {set_in:?}: {set:?}; list {list_in:?}; effects {effects_in:?}");
    let list = list.unwrap();
    assert!(matches!(set, Ok(Response::Ok { .. })), "{set:?}");
    assert!(listed(&list, "aurora") && listed(&list, "plasma"), "{list:?}");
    assert!(matches!(effects, Ok(Response::Json { .. })), "{effects:?}");
    for d in [set_in, list_in, effects_in] {
        assert!(d >= Duration::from_millis(1900) && d < Duration::from_millis(3000), "{d:?}");
    }
    assert!(recorder.0.lock().unwrap().is_empty(), "no plan before the first scan");
    gate.store(false, Ordering::SeqCst);
    let plan = wait_plan(&recorder, Duration::from_secs(10)).expect("the first plan after the scan");
    assert_eq!(program_names(&plan), ["plasma"], "the override set before the first scan");
    tx.send(ControlEvent::Shutdown).unwrap();
    handle.join().unwrap();
    let _ = std::fs::remove_dir_all(root);
}

/// The first plan without any user package (the search directories do not exist) and with a
/// scan that finds only broken things (a file where a directory should be, a package without a
/// shader, a manifest that does not parse): the first plan comes quickly and shows the
/// configured built-in.
#[test]
fn ok_the_first_plan_without_user_packages_and_with_a_failing_scan() {
    // No directories at all.
    let root = std::env::temp_dir().join(format!("tessera-review-p11a4-{}-missing", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let t = Instant::now();
    let (tx, handle, recorder) = spawn("[wallpaper]\nenabled = true\ndefault = \"nebula\"\n", search_in(root));
    let plan = wait_plan(&recorder, Duration::from_secs(5)).expect("a first plan without user packages");
    println!("first plan without user packages after {:?}", t.elapsed());
    assert_eq!(program_names(&plan), ["nebula"]);
    tx.send(ControlEvent::Shutdown).unwrap();
    handle.join().unwrap();

    // Broken things only.
    let root = temp_dir("broken");
    std::fs::write(root.join("effects"), b"a file, not a directory").unwrap();
    let w = root.join("wallpapers");
    std::fs::create_dir_all(w.join("noshader")).unwrap();
    std::fs::write(w.join("noshader").join("wallpaper.toml"), "description = \"x\"\n").unwrap();
    std::fs::create_dir_all(w.join("badtoml")).unwrap();
    std::fs::write(w.join("badtoml").join("wallpaper.toml"), "description = = \n").unwrap();
    std::fs::write(w.join("badtoml").join("shader.hlsl"), SHADER).unwrap();
    let t = Instant::now();
    let (tx, handle, recorder) = spawn("[wallpaper]\nenabled = true\ndefault = \"nebula\"\n", search_in(root.clone()));
    let plan = wait_plan(&recorder, Duration::from_secs(5)).expect("a first plan with a failing scan");
    println!("first plan with broken packages after {:?}", t.elapsed());
    assert_eq!(program_names(&plan), ["nebula"]);
    let (list, _) = ask(&tx, FxRequest::ListWallpapers);
    println!("{}", format!("{list:?}").chars().take(400).collect::<String>());
    tx.send(ControlEvent::Shutdown).unwrap();
    handle.join().unwrap();
    let _ = std::fs::remove_dir_all(root);
}

/// The reload of the configuration (the standard loader of `tessera-fx`) still looks for the
/// image and video files: a missing video is warned about. (Only the start leaves that out.)
#[test]
fn ok_the_reload_still_checks_the_media_files() {
    let root = temp_dir("reload");
    let user = root.join("tessera.toml");
    let missing = root.join("nowhere.mp4");
    std::fs::write(
        &user,
        format!("[wallpaper.scenes.sea]\nbackground = {{ video = '{}' }}\n", missing.display()).replace('\\', "/"),
    )
    .unwrap();
    let (loaded, error) = standard_loader(Some(user))();
    let warnings: Vec<String> = loaded.warnings.iter().map(ToString::to_string).collect();
    println!("{error:?} {warnings:?}");
    assert!(warnings.iter().any(|w| w.contains("does not exist")), "{warnings:?}");
    let _ = std::fs::remove_dir_all(root);
}

/// The start of `tessera-fx` loads its configuration without the file checks: a configuration
/// that names a video and a layer image on an unreachable share loads at once; with the checks
/// (`tesserac check`, the reload) it takes the network timeout and warns.
#[test]
#[ignore = "waits for the timeout of an unreachable network path"]
fn info_start_options_skip_the_unreachable_media() {
    let root = temp_dir("unc");
    let user = root.join("tessera.toml");
    std::fs::write(
        &user,
        "[wallpaper.scenes.sea]\nbackground = { video = '\\\\192.0.2.1\\share\\sea.mp4' }\n\
         layers = [{ image = '\\\\192.0.2.1\\share\\lake.png' }]\n",
    )
    .unwrap();
    let sources = tessera_config::Sources { machine_defaults: None, user: user.clone(), policy: None };
    let t = Instant::now();
    let (fast, _) = tessera_config::load_from_with_fallback(
        &sources,
        &tessera_config::LoadOptions::unverified().without_file_checks(),
    );
    let without = t.elapsed();
    let t = Instant::now();
    let (slow, _) = tessera_config::load_from_with_fallback(&sources, &tessera_config::LoadOptions::unverified());
    let with = t.elapsed();
    let count = |w: &[tessera_config::Diagnostic]| w.iter().filter(|d| d.message.contains("does not exist")).count();
    println!(
        "without file checks {without:?} ({} warnings), with {with:?} ({} warnings)",
        count(&fast.warnings),
        count(&slow.warnings)
    );
    assert!(without < Duration::from_millis(500), "{without:?}");
    assert_eq!(count(&fast.warnings), 0);
    assert_eq!(count(&slow.warnings), 2);
    let _ = std::fs::remove_dir_all(root);
}

// ---------------------------------------------------------------------------------------------
// P11v4-N1: the LEDs before the first package scan
// ---------------------------------------------------------------------------------------------

fn write_effect(root: &Path, name: &str) {
    let dir = root.join("effects").join(name);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("effect.toml"), format!("description = \"{name}\"\n")).unwrap();
    std::fs::write(dir.join("shader.hlsl"), SHADER).unwrap();
}

struct Held {
    plan: Option<RenderPlan>,
    gate: Arc<AtomicBool>,
    tx: Sender<ControlEvent>,
    handle: std::thread::JoinHandle<()>,
    recorder: Recorder,
}

impl Held {
    /// Lets the scan through, then stops the controller.
    fn finish(self) {
        self.gate.store(false, Ordering::SeqCst);
        self.tx.send(ControlEvent::Shutdown).unwrap();
        self.handle.join().unwrap();
    }
}

/// The controller while its first scan is held up (a package directory on a drive that is
/// away), and its first plan within a second.
fn first_plan_before_the_scan(config: &str, root: &Path) -> Held {
    let gate = Arc::new(AtomicBool::new(true));
    let search = gated(search_in(root.to_path_buf()), Arc::clone(&gate), 0, Arc::new(AtomicUsize::new(0)));
    let (tx, handle, recorder) = spawn(config, search);
    let plan = wait_plan(&recorder, Duration::from_secs(1));
    Held { plan, gate, tx, handle, recorder }
}

fn effect_program(plan: &RenderPlan) -> Option<Arc<tessera_fx::package::Program>> {
    match plan.canvas() {
        Some(CanvasSource::Effect { program, .. }) => Some(Arc::clone(program)),
        _ => None,
    }
}

/// Waits for a recorded plan that `pred` accepts.
fn wait_for(recorder: &Recorder, pred: impl Fn(&RenderPlan) -> bool) -> RenderPlan {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(p) = recorder.0.lock().unwrap().iter().find(|p| pred(p)).cloned() {
            return p;
        }
        assert!(Instant::now() < deadline, "no such plan: {} plans", recorder.0.lock().unwrap().len());
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// P11v4-N1: a built-in effect and the screen as the source start at once, without waiting for
/// the package scan; the wallpaper waits for it. When the scan arrives the plan gets the
/// wallpaper and keeps the effect (the same program: the LEDs do not restart).
#[test]
fn ok_p11v4_n1_the_leds_do_not_wait_for_the_package_scan() {
    let root = temp_dir("leds-early");
    let t = Instant::now();
    let held =
        first_plan_before_the_scan("[wallpaper]\nenabled = true\n[rgb]\nenabled = true\neffect = \"rainbow\"\n", &root);
    let plan = held.plan.clone().expect("a plan for the LEDs before the scan");
    println!("LEDs planned after {:?}", t.elapsed());
    assert!(plan.surfaces.is_empty(), "no wallpaper before the scan");
    let early = effect_program(&plan).expect("the effect");
    assert_eq!(early.name, "rainbow");
    held.gate.store(false, Ordering::SeqCst);
    let full = wait_for(&held.recorder, |p| !p.surfaces.is_empty());
    assert_eq!(program_names(&full), ["aurora"]);
    let after = effect_program(&full).expect("the effect after the scan");
    assert!(Arc::ptr_eq(&after, &early), "the effect restarted");
    held.finish();

    // Screen ambience needs no package either (it starts once the monitors are known).
    let held = first_plan_before_the_scan(
        "[wallpaper]
enabled = true
[rgb]
enabled = true
source = \"screen\"
",
        &root,
    );
    let plan = wait_for(&held.recorder, |p| matches!(p.canvas(), Some(CanvasSource::Screen { .. })));
    assert!(plan.surfaces.is_empty(), "no wallpaper before the scan");
    assert!(held.gate.load(Ordering::SeqCst), "the scan is still held up");
    held.finish();
    let _ = std::fs::remove_dir_all(root);
}

/// An effect of the user waits for the scan (it is not known before), and so does
/// `source = "wallpaper"`; without RGB nothing is planned before the scan.
#[test]
fn ok_an_effect_of_the_user_waits_for_the_scan() {
    let root = temp_dir("leds-user");
    write_effect(&root, "mine");
    let held =
        first_plan_before_the_scan("[wallpaper]\nenabled = true\n[rgb]\nenabled = true\neffect = \"mine\"\n", &root);
    assert!(held.plan.is_none(), "planned before the scan: {:?}", held.plan);
    held.gate.store(false, Ordering::SeqCst);
    let plan = wait_for(&held.recorder, |_| true);
    let effect = effect_program(&plan).expect("the effect after the scan");
    assert_eq!(effect.name, "mine");
    assert!(effect.source.is_ok(), "{:?}", effect.source);
    held.finish();
    for config in [
        "[wallpaper]\nenabled = true\n[rgb]\nenabled = true\nsource = \"wallpaper\"\n",
        "[wallpaper]\nenabled = true\n",
    ] {
        let held = first_plan_before_the_scan(config, &root);
        assert!(held.plan.is_none(), "{config}: planned before the scan: {:?}", held.plan);
        held.finish();
    }
    let _ = std::fs::remove_dir_all(root);
}

/// A user effect with the name of a built-in: the built-in runs before the scan, the user's
/// package replaces it when the scan arrives.
#[test]
fn ok_a_user_effect_replaces_the_built_in_of_its_name_after_the_scan() {
    let root = temp_dir("leds-shadow");
    write_effect(&root, "rainbow");
    let held =
        first_plan_before_the_scan("[wallpaper]\nenabled = true\n[rgb]\nenabled = true\neffect = \"rainbow\"\n", &root);
    let builtin = effect_program(held.plan.as_ref().expect("the built-in before the scan")).unwrap();
    held.gate.store(false, Ordering::SeqCst);
    let replaced = wait_for(&held.recorder, |p| effect_program(p).is_some_and(|e| e.hash != builtin.hash));
    assert_eq!(effect_program(&replaced).unwrap().name, "rainbow");
    held.finish();
    let _ = std::fs::remove_dir_all(root);
}
