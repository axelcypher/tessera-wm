//! Review phase 11, attempt 6 (`docs/reviews/phase-11-attempt-6.md`): the early LEDs before the
//! first package scan after P11v5-N1 (`Service::emit_before_scan`). Harness as in
//! `crates/fx/tests/review_p11a5.rs`. Run temporarily as `crates/fx/tests/review_p11a6.rs`:
//!
//! ```text
//! cargo +1.97.0 test -p tessera-fx --test review_p11a6 -- --nocapture --test-threads 1
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout, clippy::too_many_lines)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;
use tessera_core::{MonitorInfo, Rect};
use tessera_fx::audio::SharedAudio;
use tessera_fx::control::{ConfigLoader, ControlEvent, Controller, Platform};
use tessera_fx::package::{Origin, SearchDir};
use tessera_fx::plan::{CanvasSource, RenderPlan, SharedTelemetry, WindowConfig};
use tessera_fx::service::{Input, SearchFn, Service};
use tokio::sync::broadcast;

#[derive(Default, Clone)]
struct Recorder {
    plans: Arc<Mutex<Vec<RenderPlan>>>,
}

impl Platform for Recorder {
    fn plan(&mut self, plan: RenderPlan) {
        self.plans.lock().unwrap().push(plan);
    }
    fn windows(&mut self, _: WindowConfig) {}
    fn audio(&mut self, _: bool) {}
}

impl Recorder {
    fn count(&self) -> usize {
        self.plans.lock().unwrap().len()
    }
    fn wait(&self, what: &str, pred: impl Fn(&RenderPlan) -> bool) -> RenderPlan {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(p) = self.plans.lock().unwrap().iter().rev().find(|p| pred(p)).cloned() {
                return p;
            }
            assert!(Instant::now() < deadline, "no plan with {what}: {} plans", self.count());
            std::thread::sleep(Duration::from_millis(5));
        }
    }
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
    let dir = std::env::temp_dir().join(format!("tessera-review-p11a6-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Searches `root`, but only once `gate` is open (`false`): the first scan is held up.
fn gated(root: PathBuf, gate: Arc<AtomicBool>) -> SearchFn {
    Arc::new(move |kind, extra| {
        while gate.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(5));
        }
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

struct Running {
    tx: Sender<ControlEvent>,
    handle: std::thread::JoinHandle<()>,
    recorder: Recorder,
    gate: Arc<AtomicBool>,
}

impl Running {
    fn start(config: &str, root: &Path) -> Self {
        let gate = Arc::new(AtomicBool::new(true));
        let cfg = tessera_config::parse_str(config, "test").unwrap();
        let service = Service::new(&cfg, "tessera.toml".into(), None, gated(root.to_path_buf(), Arc::clone(&gate)));
        let (tx, rx) = crossbeam_channel::unbounded();
        let (ntx, _) = broadcast::channel(16);
        let recorder = Recorder::default();
        let loader: ConfigLoader = Arc::new(|| panic!("no reload from files in these tests"));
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
        Self { tx, handle, recorder, gate }
    }

    fn reload(&self, text: &str) {
        self.tx.send(ControlEvent::ConfigLoaded(loaded(text), None)).unwrap();
    }

    fn finish(self) {
        self.gate.store(false, Ordering::SeqCst);
        self.tx.send(ControlEvent::Shutdown).unwrap();
        self.handle.join().unwrap();
    }
}

fn effect_name(plan: &RenderPlan) -> Option<String> {
    match plan.canvas() {
        Some(CanvasSource::Effect { program, .. }) => Some(program.name.clone()),
        _ => None,
    }
}

const EARLY: &str = "[wallpaper]\nenabled = true\n[rgb]\nenabled = true\neffect = \"rainbow\"\n";
const OFF: &str = "[wallpaper]\nenabled = true\n[rgb]\nenabled = true\nsource = \"off\"\n";
const DISABLED: &str = "[wallpaper]\nenabled = true\n[rgb]\nenabled = false\neffect = \"rainbow\"\n";

/// P11v5-N1 the other way round: the early LEDs switched off before the scan come back with
/// a built-in when the next configuration allows it again, still before the scan (from
/// `source = "off"` and from `enabled = false`), and the scan keeps them.
#[test]
fn ok_p11a6_early_leds_come_back_before_the_scan() {
    let root = temp_dir("back");
    for (what, off) in [("source = \"off\"", OFF), ("enabled = false", DISABLED)] {
        let run = Running::start(EARLY, &root);
        run.recorder.wait("the built-in effect", |p| effect_name(p).as_deref() == Some("rainbow"));
        run.reload(off);
        run.recorder.wait("the LEDs off", |p| p.canvas().is_none());
        let n = run.recorder.count();
        run.reload("[wallpaper]\nenabled = true\n[rgb]\nenabled = true\neffect = \"wave\"\n");
        let back = run.recorder.wait("wave", |p| effect_name(p).as_deref() == Some("wave"));
        println!("{what}: {} plans, back with wave: rgb {}", run.recorder.count(), back.rgb.is_some());
        assert!(run.recorder.count() > n, "{what}");
        assert!(back.surfaces.is_empty(), "{what}: no wallpaper before the scan");
        run.gate.store(false, Ordering::SeqCst);
        let full = run.recorder.wait("a wallpaper", |p| !p.surfaces.is_empty());
        assert_eq!(effect_name(&full).as_deref(), Some("wave"), "{what}");
        run.finish();
    }
    let _ = std::fs::remove_dir_all(root);
}

/// A start without early LEDs (`source = "off"`) plans nothing before the scan, and a reload
/// within the waiting sources (to `enabled = false`) does not plan either: the desktop keeps
/// its wallpaper and no renderer starts before the scan.
#[test]
fn ok_p11a6_no_plan_before_the_scan_without_early_leds() {
    let root = temp_dir("none");
    let run = Running::start(OFF, &root);
    std::thread::sleep(Duration::from_millis(300));
    run.reload(DISABLED);
    std::thread::sleep(Duration::from_millis(300));
    let before = run.recorder.count();
    println!("plans before the scan: {before}");
    assert_eq!(before, 0);
    run.gate.store(false, Ordering::SeqCst);
    let full = run.recorder.wait("a wallpaper", |p| !p.surfaces.is_empty());
    assert!(full.rgb.is_none(), "RGB is disabled");
    run.finish();
    let _ = std::fs::remove_dir_all(root);
}
