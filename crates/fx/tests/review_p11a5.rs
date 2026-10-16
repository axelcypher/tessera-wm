//! Tests of the review of phase 11, attempt 5 (`docs/reviews/phase-11-attempt-5.md`), taken
//! over from `review-tests/phase-11-attempt-5.rs`: the LEDs before the first package scan
//! (P11v4-N1, `Service::emit_before_scan`) and a reload before that scan (P11v5-N1). Against the
//! public API of `tessera-fx`:
//!
//! ```text
//! cargo +1.97.0 test -p tessera-fx --test review_p11a5 -- --nocapture --test-threads 1
//! ```
//!
//! No Tessera program, no pipe, no device: the controller runs in-process with a recording
//! platform, and the first scan is held up by a search function that waits for a gate.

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

const SHADER: &str = "float4 main(float4 p : SV_Position, float2 uv : TEXCOORD0) : SV_Target { return 1; }";

#[derive(Default, Clone)]
struct Recorder {
    plans: Arc<Mutex<Vec<RenderPlan>>>,
    windows: Arc<Mutex<usize>>,
}

impl Platform for Recorder {
    fn plan(&mut self, plan: RenderPlan) {
        self.plans.lock().unwrap().push(plan);
    }
    fn windows(&mut self, _: WindowConfig) {
        *self.windows.lock().unwrap() += 1;
    }
    fn audio(&mut self, _: bool) {}
}

impl Recorder {
    fn last(&self) -> Option<RenderPlan> {
        self.plans.lock().unwrap().last().cloned()
    }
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
    let dir = std::env::temp_dir().join(format!("tessera-review-p11a5-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_effect(root: &Path, name: &str) {
    let dir = root.join("effects").join(name);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("effect.toml"), format!("description = \"{name}\"\n")).unwrap();
    std::fs::write(dir.join("shader.hlsl"), SHADER).unwrap();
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

/// P11v5-N1: before the first scan the LEDs run with a built-in effect. A configuration that
/// then turns them off, or to a source that has to wait for the scan, reaches the renderer at
/// once: the LEDs go off (no `rgb` when RGB is disabled, otherwise no canvas) until the scan
/// brings the right plan. Without this the built-in kept running until the scan arrived (with a
/// drive that is away, about 20 s).
#[test]
fn ok_p11v5_n1_a_reload_before_the_scan_stops_the_early_leds() {
    let root = temp_dir("reload");
    write_effect(&root, "mine");
    for (what, text, rgb_planned, after_scan) in [
        (
            "rgb.enabled = false",
            "[wallpaper]
enabled = true
[rgb]
enabled = false
effect = \"rainbow\"
",
            false,
            None,
        ),
        (
            "source = \"off\"",
            "[wallpaper]
enabled = true
[rgb]
enabled = true
source = \"off\"
",
            true,
            None,
        ),
        (
            "an effect of the user",
            "[wallpaper]
enabled = true
[rgb]
enabled = true
effect = \"mine\"
",
            true,
            Some("mine"),
        ),
        (
            "source = \"wallpaper\"",
            "[wallpaper]
enabled = true
[rgb]
enabled = true
source = \"wallpaper\"
",
            true,
            None,
        ),
    ] {
        let run = Running::start(EARLY, &root);
        let early = run.recorder.wait("the built-in effect", |p| effect_name(p).as_deref() == Some("rainbow"));
        assert!(early.surfaces.is_empty());
        let before = run.recorder.count();
        run.reload(text);
        let off = run.recorder.wait("the LEDs off", |p| p.canvas().is_none());
        println!("{what}: {} plans; the LEDs went off (rgb planned: {})", run.recorder.count(), off.rgb.is_some());
        assert!(run.recorder.count() > before, "{what}: no new plan");
        assert!(off.surfaces.is_empty(), "{what}: no wallpaper before the scan");
        assert_eq!(off.rgb.is_some(), rgb_planned, "{what}");
        assert!(effect_name(&run.recorder.last().unwrap()).is_none(), "{what}: the built-in keeps running");
        // The scan brings the right plan.
        run.gate.store(false, Ordering::SeqCst);
        let full = run.recorder.wait("a wallpaper", |p| !p.surfaces.is_empty());
        assert_eq!(effect_name(&full).as_deref(), after_scan, "{what}");
        run.finish();
    }
    let _ = std::fs::remove_dir_all(root);
}

/// A reload that keeps the LEDs early (another built-in, a changed parameter) takes effect at
/// once; the wallpaper windows still wait for the scan; when the scan arrives the plan gets the
/// wallpaper and keeps the effect.
#[test]
fn ok_p11a5_early_leds_follow_a_reload_and_the_wallpaper_waits() {
    let root = temp_dir("follow");
    let run = Running::start(EARLY, &root);
    run.recorder.wait("the built-in effect", |p| effect_name(p).as_deref() == Some("rainbow"));
    run.reload("[wallpaper]\nenabled = true\n[rgb]\nenabled = true\neffect = \"breathing\"\n");
    run.reload("[wallpaper]\nenabled = true\n[rgb]\nenabled = true\neffect = \"wave\"\n");
    let wave = run.recorder.wait("wave", |p| effect_name(p).as_deref() == Some("wave"));
    assert!(wave.surfaces.is_empty(), "no wallpaper before the scan");
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(*run.recorder.windows.lock().unwrap(), 0, "no wallpaper windows before the scan");
    run.gate.store(false, Ordering::SeqCst);
    let full = run.recorder.wait("a wallpaper", |p| !p.surfaces.is_empty());
    assert_eq!(effect_name(&full).as_deref(), Some("wave"));
    let windows = *run.recorder.windows.lock().unwrap();
    println!("{} plans, {windows} window configurations after the scan", run.recorder.count());
    assert!(windows > 0, "the wallpaper windows after the scan");
    run.finish();
    let _ = std::fs::remove_dir_all(root);
}
