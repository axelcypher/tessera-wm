use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use tessera_core::snapshot::{ContainerSnapshot, MonitorSnapshot, WorkspaceSnapshot};
use tessera_core::{MonitorInfo, Rect, StateSnapshot};
use tessera_ipc::{FxRequest, Response};

use super::*;
use crate::package::files::testutil::TempDir;
use crate::package::{Origin, SearchDir};
use crate::plan::{SurfaceTelemetry, Telemetry};

const SHADER: &str = "float4 main(float4 p : SV_Position, float2 uv : TEXCOORD0) : SV_Target { return 1; }";

struct Fixture {
    service: Service,
    tmp: TempDir,
    now: Instant,
}

fn monitor(id: &str, x: i32) -> MonitorInfo {
    MonitorInfo {
        id: id.into(),
        name: format!("Monitor {id}"),
        serial: String::new(),
        rect: Rect::new(x, 0, 1920, 1080),
        work_area: Rect::new(x, 0, 1920, 1040),
        dpi: 96,
        primary: x == 0,
    }
}

fn config(text: &str) -> Config {
    tessera_config::parse_str(text, "test").unwrap()
}

impl Fixture {
    fn new(config_text: &str) -> Self {
        let tmp = TempDir::new("service");
        let user = tmp.path().join("user");
        let search: SearchFn =
            Arc::new(move |kind, _extra| vec![SearchDir { path: user.join(kind.dir_name()), origin: Origin::User }]);
        let service = Service::new(&config(config_text), PathBuf::from("tessera.toml"), None, search);
        let mut f = Self { service, tmp, now: Instant::now() };
        let _ = f.service.start();
        let _ = f.input(Input::Monitors(vec![monitor("B", 1920), monitor("A", 0)]));
        f
    }

    fn input(&mut self, input: Input) -> Outputs {
        self.service.handle(input, self.now)
    }

    fn request(&mut self, request: FxRequest) -> (Response, Outputs) {
        self.service.request(request, &RuntimeInfo::default())
    }

    fn ok(&mut self, request: FxRequest) -> Outputs {
        let (response, outputs) = self.request(request);
        assert!(matches!(response, Response::Ok { .. }), "{response:?}");
        outputs
    }

    fn error(&mut self, request: FxRequest) -> String {
        match self.request(request).0 {
            Response::Error { message } => message,
            other => panic!("expected an error, got {other:?}"),
        }
    }

    fn plan(&self) -> &RenderPlan {
        self.service.emitted.plan.as_ref().unwrap()
    }

    fn names(&self) -> Vec<String> {
        self.plan().surfaces.iter().map(|s| s.program.as_ref().map(|p| p.name.clone()).unwrap_or_default()).collect()
    }

    fn status(&mut self) -> Value {
        self.service.status(&RuntimeInfo::default())
    }

    fn write_package(&self, kind: PackageKind, name: &str, manifest: &str, shader: &str) {
        let base = format!("user/{}/{name}", kind.dir_name());
        self.tmp.write(&format!("{base}/{}", kind.manifest_file()), manifest);
        self.tmp.write(&format!("{base}/shader.hlsl"), shader);
    }
}

const ENABLED: &str = "[wallpaper]\nenabled = true\n";

/// The program of a surface that shows one.
fn program(s: &SurfacePlan) -> &Arc<Program> {
    s.program.as_ref().expect("a program")
}

fn events(outputs: &Outputs) -> Vec<&str> {
    outputs.notifications.iter().map(|n| n.event.as_str()).collect()
}

#[test]
fn initial_plan_uses_the_default_on_every_monitor_in_wm_order() {
    let f = Fixture::new(ENABLED);
    let plan = f.plan();
    assert_eq!(plan.surfaces.len(), 2);
    assert_eq!(plan.surfaces[0].key, SurfaceKey::Monitor("A".into()), "position order: A is left of B");
    assert_eq!(plan.surfaces[0].monitor_index, 0);
    assert_eq!(plan.surfaces[1].monitor_index, 1);
    assert_eq!(f.names(), ["aurora", "aurora"]);
    // The default wallpaper caps its rate at 20 fps (below wallpaper.fps = 30).
    assert!(plan.surfaces.iter().all(|s| s.fps == 20 && !s.paused && !s.rgb_sample));
    assert!(plan.rgb.is_none());
    assert!(plan.needs_gpu());
    assert_eq!(
        f.service.emitted.windows,
        Some(WindowConfig { enabled: true, span: false, poll_coverage: true, track_fullscreen: true })
    );
}

#[test]
fn disabled_means_idle() {
    let mut f = Fixture::new("");
    assert!(f.plan().surfaces.is_empty());
    assert!(!f.plan().needs_gpu(), "no GPU device while idle");
    assert_eq!(f.service.emitted.audio, Some(false));
    assert!(!f.service.emitted.windows.unwrap().enabled);
    // Requests still work while idle.
    assert!(f.status()["wallpaper"]["enabled"] == false);
    let msg = match f.request(FxRequest::SetWallpaper { monitor: None, name: "plasma".into() }).0 {
        Response::Ok { message } => message.unwrap(),
        other => panic!("{other:?}"),
    };
    assert!(msg.contains("disabled"), "{msg}");
}

#[test]
fn set_wallpaper_all_and_single_monitor() {
    let mut f = Fixture::new(ENABLED);
    let out = f.ok(FxRequest::SetWallpaper { monitor: None, name: "plasma".into() });
    assert!(out.plan.is_some());
    assert_eq!(events(&out), ["wallpaper-changed"]);
    assert_eq!(f.names(), ["plasma", "plasma"]);
    let out = f.ok(FxRequest::SetWallpaper { monitor: Some(1), name: "waves".into() });
    assert_eq!(f.names(), ["plasma", "waves"]);
    let data = out.notifications[0].data.as_ref().unwrap();
    assert_eq!(data["monitors"][1]["name"], "waves");
    // Setting the same thing again changes nothing.
    let out = f.ok(FxRequest::SetWallpaper { monitor: Some(1), name: "waves".into() });
    assert!(out.plan.is_none() && out.notifications.is_empty());
    // "all monitors" replaces per-monitor overrides.
    f.ok(FxRequest::SetWallpaper { monitor: None, name: "nebula".into() });
    assert_eq!(f.names(), ["nebula", "nebula"]);
}

#[test]
fn set_wallpaper_errors() {
    let mut f = Fixture::new(ENABLED);
    let e = f.error(FxRequest::SetWallpaper { monitor: None, name: "nope".into() });
    assert!(e.contains("no wallpaper named 'nope'") && e.contains("aurora"), "{e}");
    let e = f.error(FxRequest::SetWallpaper { monitor: Some(2), name: "plasma".into() });
    assert!(e.contains("monitor 2 does not exist (2 monitors"), "{e}");
    f.write_package(PackageKind::Wallpaper, "broken", "bogus = 1", SHADER);
    let e = f.error(FxRequest::SetWallpaper { monitor: None, name: "broken".into() });
    assert!(e.contains("invalid") && e.contains("unknown field"), "{e}");
    assert_eq!(f.names(), ["aurora", "aurora"], "failed requests change nothing");
}

#[test]
fn span_mode() {
    let mut f = Fixture::new(
        "[wallpaper]\nenabled = true\nspan = true\n[[wallpaper.monitors]]\nmonitor = 0\nwallpaper = \"plasma\"\n",
    );
    let plan = f.plan();
    assert_eq!(plan.surfaces.len(), 1);
    assert_eq!(plan.surfaces[0].key, SurfaceKey::Span);
    assert_eq!(f.names(), ["plasma"], "span shows the assignment of monitor 0");
    let e = f.error(FxRequest::SetWallpaper { monitor: Some(0), name: "waves".into() });
    assert!(e.contains("span"), "{e}");
    f.ok(FxRequest::SetWallpaper { monitor: None, name: "waves".into() });
    assert_eq!(f.names(), ["waves"]);
    assert_eq!(f.plan().surfaces[0].canvas, None, "one window is its own canvas");
    assert!(f.service.emitted.windows.unwrap().span);
    // The span surface pauses only when every monitor is paused.
    let _ = f.input(Input::Desktop(DesktopState { fullscreen: vec!["A".into()], ..DesktopState::default() }));
    assert!(!f.plan().surfaces[0].paused);
    let _ =
        f.input(Input::Desktop(DesktopState { fullscreen: vec!["A".into(), "B".into()], ..DesktopState::default() }));
    assert!(f.plan().surfaces[0].paused);
}

/// `span = "desktop"`: a surface per monitor, each with its part of one canvas over all of
/// them; per-monitor pausing and per-monitor wallpapers keep working.
#[test]
fn desktop_canvas_gives_every_monitor_its_part() {
    let mut f = Fixture::new(
        "[wallpaper]\nenabled = true\nspan = \"desktop\"\n[[wallpaper.monitors]]\nmonitor = 1\nwallpaper = \"plasma\"\n",
    );
    let plan = f.plan().clone();
    assert_eq!(plan.surfaces.len(), 2, "one window per monitor");
    assert_eq!(f.names(), ["aurora", "plasma"], "per-monitor wallpapers apply");
    let canvas = tessera_config::desktop_space::DesktopCanvas::new(Rect::new(0, 0, 3840, 1080));
    let views: Vec<Option<CanvasPlacement>> = plan.surfaces.iter().map(|s| s.canvas).collect();
    assert_eq!(
        views,
        [
            Some(CanvasPlacement::new(canvas, Rect::new(0, 0, 1920, 1080))),
            Some(CanvasPlacement::new(canvas, Rect::new(1920, 0, 1920, 1080)))
        ]
    );
    assert_eq!(views[1].unwrap().view.offset, [1920.0, 0.0]);
    assert!(!f.service.emitted.windows.unwrap().span, "no window over the bounding box");
    // Pausing stays per monitor.
    let _ = f.input(Input::Desktop(DesktopState { fullscreen: vec!["A".into()], ..DesktopState::default() }));
    let paused: Vec<bool> = f.plan().surfaces.iter().map(|s| s.paused).collect();
    assert_eq!(paused, [true, false]);
    // `--monitor` works (each monitor has its own surface).
    f.ok(FxRequest::SetWallpaper { monitor: Some(0), name: "waves".into() });
    assert_eq!(f.names(), ["waves", "plasma"]);
    let status = f.status();
    assert_eq!(status["wallpaper"]["span"], "desktop");
    assert_eq!(status["wallpaper"]["monitors"][1]["canvas"]["rect"], json!([0, 0, 3840, 1080]));
    assert_eq!(status["wallpaper"]["monitors"][1]["canvas"]["view"], json!([1920.0, 0.0, 1920.0, 1080.0]));
}

/// The canvas follows hot-plug and arrangement changes, includes negative coordinates and only
/// the monitors that take part in it.
#[test]
fn desktop_canvas_follows_the_monitors_and_overrides() {
    let mut f = Fixture::new(
        "[wallpaper]\nenabled = true\nspan = \"desktop\"\n[[wallpaper.monitors]]\nmonitor = 2\nspan = \"monitor\"\n",
    );
    // A portrait monitor left of the primary one, one to the right, and a third further right
    // that keeps a picture of its own.
    let portrait = MonitorInfo { rect: Rect::new(-1080, -420, 1080, 1920), ..monitor("P", -1080) };
    let _ = f.input(Input::Monitors(vec![monitor("A", 0), portrait, monitor("C", 1920)]));
    let plan = f.plan().clone();
    let keys: Vec<SurfaceKey> = plan.surfaces.iter().map(|s| s.key.clone()).collect();
    assert_eq!(
        keys,
        [SurfaceKey::Monitor("P".into()), SurfaceKey::Monitor("A".into()), SurfaceKey::Monitor("C".into())]
    );
    let canvas = tessera_config::desktop_space::DesktopCanvas::new(Rect::new(-1080, -420, 3000, 1920));
    assert_eq!(plan.surfaces[0].canvas, Some(CanvasPlacement::new(canvas, Rect::new(-1080, -420, 1080, 1920))));
    assert_eq!(plan.surfaces[1].canvas.unwrap().view.offset, [1080.0, 420.0], "the primary monitor inside the canvas");
    assert_eq!(plan.surfaces[2].canvas, None, "monitor 2 keeps its own picture");
    assert_eq!(f.names(), ["aurora", "aurora", "aurora"], "an entry may set span alone");
    // Unplugging the portrait monitor: C becomes monitor 1 (the entry for monitor 2 no longer
    // applies), and the canvas covers A and C.
    let _ = f.input(Input::Monitors(vec![monitor("A", 0), monitor("C", 1920)]));
    let plan = f.plan();
    let wide = tessera_config::desktop_space::DesktopCanvas::new(Rect::new(0, 0, 3840, 1080));
    assert_eq!(plan.surfaces[1].canvas, Some(CanvasPlacement::new(wide, Rect::new(1920, 0, 1920, 1080))));
    // A canvas of a single monitor is that monitor.
    let _ = f.input(Input::Monitors(vec![monitor("A", 0)]));
    assert!(f.plan().surfaces[0].canvas.unwrap().view.is_whole());
    let _ = f.input(Input::Monitors(vec![monitor("A", 0), monitor("C", 1920)]));
    // Without "desktop" nothing changes for existing configurations: no canvas at all.
    let _ = f.input(Input::Config(Ok(Box::new(config(ENABLED)))));
    assert!(f.plan().surfaces.iter().all(|s| s.canvas.is_none()));
    // Single monitors can join a canvas while the rest keep their own pictures.
    let _ = f.input(Input::Config(Ok(Box::new(config(
        "[wallpaper]\nenabled = true\n[[wallpaper.monitors]]\nmonitor = 1\nspan = \"desktop\"\n",
    )))));
    let canvases: Vec<bool> = f.plan().surfaces.iter().map(|s| s.canvas.is_some()).collect();
    assert_eq!(canvases, [false, true]);
}

/// Image and video backgrounds: the plan carries the file and its fit; a fallback package is
/// prepared (but does not capture audio); the status describes the background; failures become
/// `media-error` notifications; the LEDs of a paused picture keep its last frame.
#[test]
fn image_and_video_backgrounds() {
    let mut f = Fixture::new(
        "[wallpaper]\nenabled = true\ndefault = \"photo\"\nspan = \"desktop\"\n\
         [wallpaper.scenes.photo]\nbackground = { image = \"pictures/lake.jpg\", fit = \"contain\", color = \"#102030\" }\n\
         [wallpaper.scenes.clip]\nbackground = { video = 'C:\\clips\\sea.mp4', fallback = \"spectrum\" }\n\
         [wallpaper.scenes.nothing]\nbackground = { fit = \"tile\" }\n\
         [[wallpaper.monitors]]\nmonitor = 1\nwallpaper = \"clip\"\n\
         [rgb]\nenabled = true\nsource = \"wallpaper\"\n",
    );
    let plan = f.plan().clone();
    let (photo, clip) = (&plan.surfaces[0], &plan.surfaces[1]);
    let image = photo.media.as_ref().expect("an image");
    assert_eq!(image.kind, tessera_config::fx::MediaKind::Image);
    assert_eq!(image.key.0, tessera_config::paths::config_dir().join("pictures").join("lake.jpg"));
    assert_eq!(image.key.1, None, "the file does not exist (yet)");
    assert_eq!(image.fit, tessera_config::fx::MediaFit::Contain);
    assert_eq!(image.color, tessera_core::Color::rgb(0x10, 0x20, 0x30).to_f32());
    assert!(photo.program.is_none(), "no fallback: nothing to compile");
    assert_eq!(photo.fps, 30, "at most [wallpaper] fps");
    assert!(photo.canvas.is_some(), "spanned over the desktop canvas like any background");
    let video = clip.media.as_ref().expect("a video");
    assert_eq!(video.kind, tessera_config::fx::MediaKind::Video);
    assert_eq!(program(clip).name, "spectrum", "the fallback is prepared");
    assert_eq!(f.service.emitted.audio, Some(false), "an audio fallback does not capture audio while the video plays");
    // The status describes the backgrounds.
    let status = f.status();
    let m = &status["wallpaper"]["monitors"];
    assert_eq!(m[0]["wallpaper"], Value::Null);
    assert_eq!(m[0]["scene"], "photo");
    assert_eq!(
        (m[0]["background"]["kind"].as_str(), m[0]["background"]["fit"].as_str()),
        (Some("image"), Some("contain"))
    );
    assert_eq!(m[1]["wallpaper"], "spectrum");
    assert_eq!(m[1]["background"]["kind"], "video");
    // A failure reported by the render thread is announced.
    let out = f.input(Input::Media(MediaNotice { path: video.key.0.clone(), error: "no decoder".into() }));
    assert_eq!(events(&out), ["media-error"]);
    assert_eq!(out.notifications[0].data.as_ref().unwrap()["message"], "no decoder");
    // A paused image is not rendered again for the LEDs: they keep its last frame.
    let _ = f.input(Input::Desktop(DesktopState { fullscreen: vec!["A".into()], ..DesktopState::default() }));
    assert!(matches!(f.plan().canvas(), Some(CanvasSource::Wallpaper { .. })), "{:?}", f.plan().canvas());
    // A background that names neither image nor video shows why.
    f.ok(FxRequest::SetWallpaper { monitor: Some(0), name: "nothing".into() });
    let nothing = &f.plan().surfaces[0];
    assert!(nothing.media.is_none());
    assert!(program(nothing).error().unwrap().contains("names no image, video or package"));
}

#[test]
fn manual_pause_and_notifications() {
    let mut f = Fixture::new("[wallpaper]\nenabled = true\n[rgb]\nenabled = true\n");
    let (response, out) = f.request(FxRequest::SetPaused { paused: true });
    let Response::Ok { message: Some(message) } = response else { panic!("{response:?}") };
    assert!(message.contains("not saved"), "runtime only: {message}");
    assert!(f.plan().surfaces.iter().all(|s| s.paused));
    assert!(f.plan().rgb.as_ref().unwrap().canvas.is_some(), "RGB keeps running");
    assert_eq!(events(&out), ["paused"]);
    assert_eq!(out.notifications[0].data.as_ref().unwrap()["monitors"][0]["reason"], "manual");
    let status = f.status();
    assert_eq!(status["wallpaper"]["monitors"][0]["pause_reason"], "manual");
    let out = f.ok(FxRequest::SetPaused { paused: false });
    assert!(f.plan().surfaces.iter().all(|s| !s.paused));
    assert_eq!(events(&out), ["paused"]);
}

#[test]
fn pause_inputs() {
    let mut f = Fixture::new(ENABLED);
    let _ = f.input(Input::System(SystemUpdate::OnBattery(true)));
    assert!(f.plan().surfaces.iter().all(|s| s.paused));
    let _ = f.input(Input::System(SystemUpdate::OnBattery(false)));
    let _ = f.input(Input::Desktop(DesktopState { covered: vec!["B".into()], ..DesktopState::default() }));
    let paused: Vec<bool> = f.plan().surfaces.iter().map(|s| s.paused).collect();
    assert_eq!(paused, [false, true]);
    assert_eq!(f.status()["wallpaper"]["monitors"][1]["pause_reason"], "covered");
}

fn snapshot(covered_b: bool, focused_workspace: usize) -> StateSnapshot {
    let ws = |containers: usize| WorkspaceSnapshot {
        index: 0,
        name: "1".into(),
        layout: tessera_core::Layout::default(),
        monocle: false,
        tiling: true,
        focused_container: 0,
        containers: (0..containers).map(|_| ContainerSnapshot { windows: Vec::new(), focused: 0 }).collect(),
        floating: Vec::new(),
    };
    let mon = |id: &str, index, containers| MonitorSnapshot {
        index,
        id: id.into(),
        name: id.into(),
        alias: None,
        rect: Rect::default(),
        work_area: Rect::default(),
        dpi: 96,
        focused_workspace,
        workspaces: (0..4).map(|_| ws(containers)).collect(),
    };
    StateSnapshot {
        monitors: vec![mon("A", 0, 0), mon("B", 1, usize::from(covered_b))],
        focused_monitor: 1,
        ..StateSnapshot::default()
    }
}

#[test]
fn daemon_coverage_replaces_polling() {
    let mut f = Fixture::new(ENABLED);
    let out = f.input(Input::Daemon(DaemonUpdate::State { event: "state".into(), state: Box::new(snapshot(true, 0)) }));
    assert!(!out.windows.unwrap().poll_coverage, "no polling while the daemon reports coverage");
    let paused: Vec<bool> = f.plan().surfaces.iter().map(|s| s.paused).collect();
    assert_eq!(paused, [false, true]);
    let out = f.input(Input::Daemon(DaemonUpdate::Disconnected));
    assert!(out.windows.unwrap().poll_coverage);
    assert!(f.plan().surfaces.iter().all(|s| !s.paused));
}

#[test]
fn workspace_flash() {
    let mut f = Fixture::new("[rgb]\nenabled = true\nworkspace_colors = [\"#ff0000\", \"#00ff00\"]\n");
    let out =
        f.input(Input::Daemon(DaemonUpdate::State { event: "state".into(), state: Box::new(snapshot(false, 0)) }));
    assert!(out.plan.is_none_or(|p| p.rgb.unwrap().flash.is_none()), "the initial snapshot does not flash");
    // A "workspace" event that does not switch (e.g. a rename) does not flash either.
    let _ =
        f.input(Input::Daemon(DaemonUpdate::State { event: "workspace".into(), state: Box::new(snapshot(false, 0)) }));
    assert!(f.plan().rgb.as_ref().unwrap().flash.is_none());
    f.now += std::time::Duration::from_secs(1);
    let _ =
        f.input(Input::Daemon(DaemonUpdate::State { event: "workspace".into(), state: Box::new(snapshot(false, 3)) }));
    let flash = f.plan().rgb.as_ref().unwrap().flash.unwrap();
    assert_eq!(flash.color, [0.0, 1.0, 0.0, 1.0], "workspace 3 -> colour 3 % 2 = 1");
    assert_eq!(flash.started, f.now);
    // Without colours there is no flash.
    let mut g = Fixture::new("[rgb]\nenabled = true\n");
    let _ =
        g.input(Input::Daemon(DaemonUpdate::State { event: "workspace".into(), state: Box::new(snapshot(false, 1)) }));
    assert!(g.plan().rgb.as_ref().unwrap().flash.is_none());
}

#[test]
fn rgb_sources() {
    let mut f = Fixture::new("[rgb]\nenabled = true\n");
    let canvas = |f: &Fixture| f.plan().rgb.as_ref().unwrap().canvas.clone();
    match canvas(&f) {
        Some(CanvasSource::Effect { program, fps, .. }) => {
            assert_eq!(program.name, "rainbow");
            assert_eq!(fps, 30);
        }
        other => panic!("{other:?}"),
    }
    let out = f.ok(FxRequest::SetEffect { name: "static".into() });
    assert_eq!(events(&out), ["effect-changed"]);
    match canvas(&f) {
        Some(CanvasSource::Effect { program, fps, .. }) => {
            assert_eq!(program.name, "static");
            assert_eq!(fps, 5, "the package caps its render rate");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(f.plan().rgb.as_ref().unwrap().fps, 30, "devices still update at rgb.fps");
    assert!(f.error(FxRequest::SetEffect { name: "nope".into() }).contains("rainbow"));

    // Wallpaper source without wallpapers falls back to the effect.
    let _ = f.input(Input::Config(Ok(Box::new(config("[rgb]\nenabled = true\nsource = \"wallpaper\"\n")))));
    assert!(matches!(canvas(&f), Some(CanvasSource::Effect { .. })));
    let _ = f.input(Input::Config(Ok(Box::new(config(
        "[wallpaper]\nenabled = true\n[rgb]\nenabled = true\nsource = \"wallpaper\"\nsample_monitor = 1\n",
    )))));
    assert_eq!(canvas(&f), Some(CanvasSource::Wallpaper { key: SurfaceKey::Monitor("B".into()), region: FULL_REGION }));
    let samples: Vec<bool> = f.plan().surfaces.iter().map(|s| s.rgb_sample).collect();
    assert_eq!(samples, [false, true]);
    // A sample monitor that does not exist falls back to the first monitor (with a note).
    let _ = f.input(Input::Config(Ok(Box::new(config(
        "[wallpaper]\nenabled = true\n[rgb]\nenabled = true\nsource = \"wallpaper\"\nsample_monitor = 7\n",
    )))));
    assert_eq!(canvas(&f), Some(CanvasSource::Wallpaper { key: SurfaceKey::Monitor("A".into()), region: FULL_REGION }));
    assert!(f.status()["rgb"]["note"].as_str().unwrap().contains("sample_monitor = 7"));
    // In span mode the sampled region is the sample monitor's part of the span.
    let _ = f.input(Input::Config(Ok(Box::new(config(
        "[wallpaper]\nenabled = true\nspan = true\n[rgb]\nenabled = true\nsource = \"wallpaper\"\nsample_monitor = 1\n",
    )))));
    assert_eq!(canvas(&f), Some(CanvasSource::Wallpaper { key: SurfaceKey::Span, region: [0.5, 0.0, 0.5, 1.0] }));
    assert!(f.plan().surfaces[0].rgb_sample);
    let _ = f.input(Input::Config(Ok(Box::new(config(
        "[wallpaper]\nenabled = true\n[rgb]\nenabled = true\nsource = \"wallpaper\"\nsample_monitor = 1\n",
    )))));

    // Idle switches the LEDs off.
    let _ = f.input(Input::System(SystemUpdate::Locked(true)));
    assert_eq!(canvas(&f), None);
    assert_eq!(f.status()["rgb"]["off_reason"], "locked");
    let _ = f.input(Input::System(SystemUpdate::Locked(false)));
    let _ = f.input(Input::Config(Ok(Box::new(config("[rgb]\nenabled = true\nsource = \"off\"\n")))));
    assert_eq!(canvas(&f), None);
    assert!(f.plan().rgb.is_some(), "the device manager stays alive to keep the LEDs off");
}

#[test]
fn params_resolve_and_update_without_recompiling() {
    let text = "[wallpaper]\nenabled = true\n[wallpaper.params.aurora]\nspeed = 2.0\n\
                [[wallpaper.monitors]]\nmonitor = 1\nwallpaper = \"aurora\"\nparams = { speed = 3.0, intensity = 9.0 }\n";
    let mut f = Fixture::new(text);
    let plan = f.plan().clone();
    assert_eq!(plan.surfaces[0].params[0][0], 2.0, "global params");
    assert_eq!(plan.surfaces[1].params[0][0], 3.0, "per-monitor params win");
    assert_eq!(plan.surfaces[1].params[1][0], 3.0, "clamped to max");
    let status = f.status();
    assert!(status["wallpaper"]["monitors"][1]["param_warnings"][0].as_str().unwrap().contains("intensity"));

    let out = f.input(Input::Config(Ok(Box::new(config(&text.replace("speed = 2.0", "speed = 0.5"))))));
    let new = out.plan.unwrap();
    assert_eq!(new.surfaces[0].params[0][0], 0.5);
    assert!(Arc::ptr_eq(program(&new.surfaces[0]), program(&plan.surfaces[0])), "same program, no recompilation");

    // A runtime switch to another wallpaper drops the per-monitor params of the old one.
    f.ok(FxRequest::SetWallpaper { monitor: Some(1), name: "plasma".into() });
    assert_eq!(f.plan().surfaces[1].params[0][0], 0.6, "plasma default speed");
}

#[test]
fn effect_params_apply_to_the_configured_effect_only() {
    let mut f = Fixture::new("[rgb]\nenabled = true\neffect = \"static\"\neffect_params = { color = \"#ff0000\" }\n");
    let params = |f: &Fixture| match f.plan().rgb.as_ref().unwrap().canvas.as_ref().unwrap() {
        CanvasSource::Effect { params, .. } => params[0],
        other => panic!("{other:?}"),
    };
    assert_eq!(params(&f), [1.0, 0.0, 0.0, 1.0]);
    f.ok(FxRequest::SetEffect { name: "breathing".into() });
    assert_eq!(params(&f), [0.0, 168.0 / 255.0, 1.0, 1.0], "breathing uses its own default colour");
    f.ok(FxRequest::SetEffect { name: "static".into() });
    assert_eq!(params(&f), [1.0, 0.0, 0.0, 1.0]);
}

#[test]
fn fps_caps() {
    let mut f = Fixture::new("[wallpaper]\nenabled = true\ndefault = \"gradient\"\n");
    assert!(f.plan().surfaces.iter().all(|s| s.fps == 15), "package cap");
    let _ =
        f.input(Input::Config(Ok(Box::new(config("[wallpaper]\nenabled = true\ndefault = \"gradient\"\nfps = 10\n")))));
    assert!(f.plan().surfaces.iter().all(|s| s.fps == 10), "config is lower");
}

#[test]
fn config_reload_and_errors() {
    let mut f = Fixture::new(ENABLED);
    f.ok(FxRequest::SetWallpaper { monitor: None, name: "plasma".into() });
    // Unrelated change keeps the runtime override.
    let _ = f.input(Input::Config(Ok(Box::new(config("[wallpaper]\nenabled = true\nfps = 20\n")))));
    assert_eq!(f.names(), ["plasma", "plasma"]);
    assert!(f.plan().surfaces.iter().all(|s| s.fps == 20));
    // Editing the assignments clears it.
    let out =
        f.input(Input::Config(Ok(Box::new(config("[wallpaper]\nenabled = true\nfps = 20\ndefault = \"waves\"\n")))));
    assert_eq!(f.names(), ["waves", "waves"]);
    assert_eq!(events(&out), ["wallpaper-changed"]);
    // A broken configuration keeps the old one and is reported.
    let out = f.input(Input::Config(Err("line 3: unknown field".into())));
    assert!(out.plan.is_none());
    assert_eq!(f.status()["config"]["error"], "line 3: unknown field");
    // Disabling removes the surfaces and windows.
    let out = f.input(Input::Config(Ok(Box::new(config("")))));
    assert!(out.plan.unwrap().surfaces.is_empty());
    assert!(!out.windows.unwrap().enabled);
    assert_eq!(f.status()["config"]["error"], Value::Null);
}

#[test]
fn hot_reload_of_user_packages() {
    let mut f = Fixture::new("[wallpaper]\nenabled = true\ndefault = \"mine\"\n");
    assert!(program(&f.plan().surfaces[0]).error().unwrap().contains("no wallpaper named 'mine'"));
    f.write_package(PackageKind::Wallpaper, "mine", "", SHADER);
    let out = f.input(Input::PackagesChanged);
    let first = program(&out.plan.unwrap().surfaces[0]).clone();
    assert!(first.error().is_none());
    assert_eq!(first.origin, Some(Origin::User));
    assert!(out.watch.is_none(), "the watched directories did not change");
    let watch = f.service.emitted.watch.clone().unwrap();
    assert_eq!(watch, [f.tmp.path().join("user/effects"), f.tmp.path().join("user/wallpapers")]);

    f.write_package(PackageKind::Wallpaper, "mine", "", "// edited\n");
    let out = f.input(Input::PackagesChanged);
    let second = program(&out.plan.unwrap().surfaces[0]).clone();
    assert_ne!(second.hash, first.hash);
    assert!(second.source.as_ref().unwrap().text.contains("// edited"));

    // Nothing changed: no new plan.
    assert!(f.input(Input::PackagesChanged).plan.is_none());
}

#[test]
fn shader_errors_are_reported_once_and_cleared() {
    let mut f = Fixture::new(ENABLED);
    let hash = program(&f.plan().surfaces[0]).hash;
    let status = |error: Option<&str>, hash| {
        Input::Shader(ShaderStatus {
            kind: PackageKind::Wallpaper,
            name: "aurora".into(),
            hash,
            error: error.map(str::to_owned),
        })
    };
    let out = f.input(status(Some("shader.hlsl(3,5): error X3004"), hash));
    assert_eq!(events(&out), ["shader-error"]);
    assert_eq!(f.status()["shader_error"]["message"], "shader.hlsl(3,5): error X3004");
    assert_eq!(f.status()["wallpaper"]["monitors"][0]["error"], "shader.hlsl(3,5): error X3004");
    assert!(f.input(status(Some("shader.hlsl(3,5): error X3004"), hash)).notifications.is_empty(), "same error");
    assert!(f.input(status(Some("other"), hash ^ 1)).notifications.is_empty(), "stale program");
    let _ = f.input(status(None, hash));
    assert_eq!(f.status()["shader_error"], Value::Null);
    assert_eq!(f.status()["wallpaper"]["monitors"][0]["error"], Value::Null);
}

#[test]
fn audio_capture_follows_consumers() {
    let mut f = Fixture::new("[wallpaper]\nenabled = true\ndefault = \"spectrum\"\n");
    assert_eq!(f.service.emitted.audio, Some(true));
    let out = f.ok(FxRequest::SetPaused { paused: true });
    assert_eq!(out.audio, Some(false), "no capture while every consumer is paused");
    let out = f.ok(FxRequest::SetPaused { paused: false });
    assert_eq!(out.audio, Some(true));
    let out = f.input(Input::Config(Ok(Box::new(config(
        "[wallpaper]\nenabled = true\ndefault = \"spectrum\"\naudio = false\n",
    )))));
    assert_eq!(out.audio, Some(false), "globally disabled");
    let out = f.input(Input::Config(Ok(Box::new(config("[rgb]\nenabled = true\neffect = \"spectrum\"\n")))));
    assert_eq!(out.audio, Some(true), "audio reactive effect");
}

/// `[wallpaper] audio_device` reaches the capture (trimmed) when it changes, so that a running
/// capture restarts with the new device.
#[test]
fn the_audio_device_reaches_the_capture() {
    let mut f = Fixture::new("[wallpaper]\nenabled = true\ndefault = \"spectrum\"\n");
    assert_eq!(f.service.emitted.audio_device.as_deref(), Some(""), "the default device");
    let text = "[wallpaper]\nenabled = true\ndefault = \"spectrum\"\naudio_device = \" USB \"\n";
    let out = f.input(Input::Config(Ok(Box::new(config(text)))));
    assert_eq!((out.audio_device.as_deref(), out.audio), (Some("USB"), None), "capture stays on, with the device");
    let out = f.input(Input::Config(Ok(Box::new(config(text)))));
    assert_eq!(out.audio_device, None, "unchanged");
    let out = f.input(Input::Config(Ok(Box::new(config("[wallpaper]\nenabled = true\ndefault = \"spectrum\"\n")))));
    assert_eq!(out.audio_device.as_deref(), Some(""), "back to the default device");
}

#[test]
fn lists_status_and_devices() {
    let mut f = Fixture::new(ENABLED);
    f.ok(FxRequest::SetWallpaper { monitor: Some(1), name: "plasma".into() });
    let Response::Json { value } = f.request(FxRequest::ListWallpapers).0 else { panic!() };
    let list = value.as_array().unwrap();
    assert_eq!(list.len(), 7);
    let plasma = list.iter().find(|p| p["name"] == "plasma").unwrap();
    assert_eq!(plasma["in_use"], serde_json::json!([1]));
    assert_eq!(plasma["origin"], "built-in");
    assert!(plasma["params"].as_array().unwrap().iter().any(|p| p["id"] == "speed"));
    let Response::Json { value } = f.request(FxRequest::ListEffects).0 else { panic!() };
    assert_eq!(value.as_array().unwrap().len(), 6);

    let info = RuntimeInfo {
        telemetry: Telemetry {
            surfaces: vec![SurfaceTelemetry {
                key: SurfaceKey::Monitor("A".into()),
                width: 1920,
                height: 1080,
                fps: 29.5,
                frame_ms: 0.4,
                gpu_ms: Some(1.25),
                frames: 100,
                layer_errors: vec!["layers[0]: cannot decode".into()],
                widgets: Vec::new(),
                media: None,
            }],
            ..Telemetry::default()
        },
        ..RuntimeInfo::default()
    };
    let (Response::Json { value }, _) = f.service.request(FxRequest::Status, &info) else { panic!() };
    assert_eq!(value["wallpaper"]["monitors"][0]["fps"], 29.5);
    assert_eq!(value["wallpaper"]["monitors"][0]["gpu_ms"], 1.25);
    assert_eq!(value["wallpaper"]["monitors"][0]["resolution"], serde_json::json!([1920, 1080]));
    assert_eq!(value["wallpaper"]["monitors"][1]["wallpaper"], "plasma");
    assert_eq!(value["wallpaper"]["runtime_override"], true);
    for key in ["version", "config", "rgb", "audio", "gpu", "shader_error", "system", "daemon_connected"] {
        assert!(value.get(key).is_some(), "status lacks {key}");
    }
    let (Response::Json { value }, _) = f.service.request(FxRequest::ListDevices, &info) else { panic!() };
    assert_eq!(value, serde_json::json!([]));
    let (Response::Pong { version, .. }, _) = f.request(FxRequest::Ping) else { panic!("expected pong") };
    assert_eq!(version, tessera_common::display_version());

    // Devices with known LEDs list their canvas positions (for the layout preview).
    let status = |name: &str, backend| tessera_rgb::DeviceStatus {
        name: name.into(),
        backend,
        state: tessera_rgb::ConnectionState::Connected,
        led_count: Some(2),
        error: None,
        controller: None,
        problem: None,
        activity: tessera_rgb::Activity::default(),
    };
    let info = RuntimeInfo {
        telemetry: Telemetry {
            devices: vec![
                status("Strip", tessera_config::fx::RgbBackend::Wled),
                status("Ram", tessera_config::fx::RgbBackend::Openrgb),
            ],
            leds: vec![tessera_rgb::DeviceLeds {
                name: "Strip".into(),
                backend: tessera_config::fx::RgbBackend::Wled,
                positions: vec![[0.25, 0.05], [0.333_333_34, 0.05]],
                geometry: tessera_config::rgb_layout::AutoGeometry::grid(1, 2),
            }],
            ..Telemetry::default()
        },
        ..RuntimeInfo::default()
    };
    let (Response::Json { value }, _) = f.service.request(FxRequest::ListDevices, &info) else { panic!() };
    assert_eq!(value[0]["name"], "Strip");
    assert_eq!(value[0]["leds"], serde_json::json!([[0.25, 0.05], [0.3333, 0.05]]));
    assert_eq!(value[0]["led_count"], 2);
    assert_eq!(value[0]["geometry"]["zones"][0]["leds"], 2, "the device geometry for the layout editor: {value}");
    assert!(value[1].get("leds").is_none(), "not known yet: {value}");
}

/// `rgb-retry` names a known device (or every device with a problem) and goes to the render
/// thread through the outputs; it changes no setting and needs RGB.
#[test]
fn rgb_retry_goes_to_the_devices() {
    use tessera_rgb::{Activity, ConnectionState, DeviceStatus, Problem};
    let status = |name: &str, state, problem: Option<Problem>| DeviceStatus {
        name: name.into(),
        backend: tessera_config::fx::RgbBackend::Wled,
        state,
        led_count: None,
        error: problem.map(|_| "no answer".to_owned()),
        controller: None,
        problem,
        activity: Activity { since: Some(1), ..Activity::default() },
    };
    let mut no_host = status("No host", ConnectionState::Failed, Some(Problem::Config));
    no_host.activity = Activity::default();
    no_host.error = Some("WLED devices need a host".into());
    let info = RuntimeInfo {
        telemetry: Telemetry {
            devices: vec![
                status("Strip", ConnectionState::Failed, Some(Problem::Unreachable)),
                status("Desk", ConnectionState::Connected, Some(Problem::Unreachable)),
                status("Fine", ConnectionState::Connected, None),
                no_host,
            ],
            ..Telemetry::default()
        },
        ..RuntimeInfo::default()
    };
    let retry = |name: Option<&str>| FxRequest::RgbRetry { device: name.map(str::to_owned) };
    let mut off = Fixture::new("");
    let (response, outputs) = off.service.request(retry(Some("Strip")), &info);
    assert!(matches!(response, Response::Error { ref message } if message.contains("RGB is disabled")), "{response:?}");
    assert_eq!(outputs.rgb_retry, None);

    let mut f = Fixture::new("[rgb]\nenabled = true\n");
    let (response, outputs) = f.service.request(retry(Some(" Strip ")), &info);
    assert!(matches!(response, Response::Ok { .. }), "{response:?}");
    assert_eq!(outputs.rgb_retry, Some(Some("Strip".to_owned())));
    let (response, outputs) = f.service.request(retry(None), &info);
    assert_eq!(
        response,
        Response::Ok { message: Some("2 RGB device(s) with a problem try to connect again now".into()) }
    );
    assert_eq!(outputs.rgb_retry, Some(None));
    let (response, outputs) = f.service.request(retry(Some("No host")), &info);
    assert_eq!(response, Response::error("'No host' has no connection to retry: WLED devices need a host"));
    assert_eq!(outputs.rgb_retry, None);
    let (response, outputs) = f.service.request(retry(Some("Ghost")), &info);
    assert!(matches!(response, Response::Error { ref message } if message.contains("no RGB device named 'Ghost'")));
    assert_eq!(outputs.rgb_retry, None);
    assert!(crate::service::settings_changed_by(&retry(None)).is_empty());
}

/// Devices placed in desktop coordinates get a canvas frame in the plan: an effect covers the
/// monitors and the devices, a spanned wallpaper is sampled as a whole (so devices on other
/// monitors sample their own monitor) and one monitor's wallpaper is its own frame. Without
/// desktop placements the plan is unchanged (no frame, the sampled monitor's part of a span).
#[test]
fn desktop_placements_frame_the_rgb_canvas() {
    const DEVICES: &str = "[[rgb.devices]]\nname = \"Mic\"\nbackend = \"wled\"\nhost = \"10.0.0.2\"\n\
                           position = [-400, 100]\nsize = [200, 300]\n";
    let frame = |f: &Fixture| f.plan().rgb.as_ref().unwrap().frame.clone();
    let canvas = |f: &Fixture| f.plan().rgb.as_ref().unwrap().canvas.clone();
    // Monitors: A at 0..1920, B at 1920..3840 (both 1080 high).
    let mut f = Fixture::new(&format!("[rgb]\nenabled = true\n{DEVICES}"));
    let effect = frame(&f).unwrap();
    assert_eq!(effect.area, DesktopRect::new(-400.0, 0.0, 4240.0, 1080.0));
    assert!(effect.visible.is_empty());
    assert_eq!(effect.legacy, DesktopRect::new(0.0, 0.0, 1920.0, 1080.0), "sample_monitor = 0");
    assert_eq!(f.status()["rgb"]["frame"]["area"]["x"], -400.0);

    let span =
        "[wallpaper]\nenabled = true\nspan = true\n[rgb]\nenabled = true\nsource = \"wallpaper\"\nsample_monitor = 1\n";
    let _ = f.input(Input::Config(Ok(Box::new(config(&format!("{span}{DEVICES}"))))));
    assert_eq!(canvas(&f), Some(CanvasSource::Wallpaper { key: SurfaceKey::Span, region: FULL_REGION }));
    let spanned = frame(&f).unwrap();
    assert_eq!(spanned.area, DesktopRect::new(0.0, 0.0, 3840.0, 1080.0));
    assert_eq!(spanned.legacy, DesktopRect::new(1920.0, 0.0, 1920.0, 1080.0));
    assert_eq!(spanned.visible.len(), 2);
    // The paused span is rendered into the canvas as a whole as well.
    f.ok(FxRequest::SetPaused { paused: true });
    let Some(CanvasSource::Proxy(proxy)) = canvas(&f) else { panic!("{:?}", canvas(&f)) };
    assert_eq!(proxy.region, FULL_REGION);
    assert_eq!(frame(&f), Some(spanned));
    f.ok(FxRequest::SetPaused { paused: false });

    let one = "[wallpaper]\nenabled = true\n[rgb]\nenabled = true\nsource = \"wallpaper\"\nsample_monitor = 1\n";
    let _ = f.input(Input::Config(Ok(Box::new(config(&format!("{one}{DEVICES}"))))));
    let b = DesktopRect::new(1920.0, 0.0, 1920.0, 1080.0);
    assert_eq!(frame(&f), Some(CanvasFrame { area: b, legacy: b, visible: vec![b] }));

    // Canvas coordinates only: no frame, and the span keeps sampling the monitor's part.
    let _ = f.input(Input::Config(Ok(Box::new(config(span)))));
    assert_eq!(frame(&f), None);
    assert_eq!(canvas(&f), Some(CanvasSource::Wallpaper { key: SurfaceKey::Span, region: [0.5, 0.0, 0.5, 1.0] }));
}

/// `rgb-preview` gives the settings app the monitors, the frame (also without desktop
/// placements: the sampled monitor), the last canvas image as hexadecimal RGB and the devices.
#[test]
fn rgb_preview_for_the_layout_editor() {
    let mut f = Fixture::new(
        "[wallpaper]\nenabled = true\n[rgb]\nenabled = true\nsource = \"wallpaper\"\nsample_monitor = 1\n",
    );
    let mut image = crate::canvas::CpuImage::from_rgba8(2, 1, 8, &[255, 0, 16, 255, 0, 128, 255, 255]).unwrap();
    let info = |image: &crate::canvas::CpuImage| RuntimeInfo {
        telemetry: Telemetry { canvas_image: Some(image.clone()), ..Telemetry::default() },
        ..RuntimeInfo::default()
    };
    let (Response::Json { value }, _) = f.service.request(FxRequest::RgbPreview, &info(&image)) else { panic!() };
    assert_eq!(value["monitors"].as_array().map(Vec::len), Some(2));
    assert_eq!(value["monitors"][1]["rect"], serde_json::json!([1920, 0, 1920, 1080]));
    assert_eq!(value["sample_monitor"], 1);
    assert_eq!(value["frame"]["area"], serde_json::json!({ "x": 1920.0, "y": 0.0, "width": 1920.0, "height": 1080.0 }));
    assert_eq!(value["frame"]["visible"].as_array().map(Vec::len), Some(1));
    assert_eq!(value["image"], serde_json::json!({ "width": 2, "height": 1, "rgb": "ff00100080ff" }));
    assert_eq!(value["devices"], serde_json::json!([]));
    // While the LEDs are off there is no image to show.
    let _ = f.input(Input::System(SystemUpdate::Locked(true)));
    image = crate::canvas::CpuImage::solid([1.0; 3]);
    let (Response::Json { value }, _) = f.service.request(FxRequest::RgbPreview, &info(&image)) else { panic!() };
    assert!(value["image"].is_null(), "{value}");
    assert_eq!(hex(&[0, 9, 10, 255]), "00090aff");
}

#[test]
fn daemon_monitor_order_is_used() {
    let mut f = Fixture::new(ENABLED);
    let mut snap = snapshot(false, 0);
    snap.monitors[0].id = "B".into();
    snap.monitors[1].id = "A".into();
    let _ = f.input(Input::Daemon(DaemonUpdate::State { event: "monitors".into(), state: Box::new(snap) }));
    let keys: Vec<(u32, SurfaceKey)> = f.plan().surfaces.iter().map(|s| (s.monitor_index, s.key.clone())).collect();
    assert_eq!(keys, [(0, SurfaceKey::Monitor("B".into())), (1, SurfaceKey::Monitor("A".into()))]);
}

/// REVIEW P5-M2: with `source = "wallpaper"` the LEDs only move while the sampled wallpaper is
/// rendered. In a tiling window manager the desktop is covered whenever a workspace has a tiled
/// window, so the sampled surface is paused and the devices freeze on its last frame (only the
/// 2 fps keepalive runs). SignalRGB-style sync keeps animating (e.g. by rendering the shader
/// directly into the 128x64 canvas while the surface itself is paused).
#[test]
fn review_rgb_wallpaper_source_keeps_animating_while_the_desktop_is_covered() {
    let mut f = Fixture::new(
        "[wallpaper]\nenabled = true\n[rgb]\nenabled = true\nsource = \"wallpaper\"\nsample_monitor = 1\n",
    );
    let _ = f.input(Input::Daemon(DaemonUpdate::State { event: "state".into(), state: Box::new(snapshot(true, 0)) }));
    let plan = f.plan();
    let frozen = matches!(
        plan.rgb.as_ref().unwrap().canvas.as_ref(),
        Some(CanvasSource::Wallpaper { key, .. }) if plan.surfaces.iter().any(|s| &s.key == key && s.paused)
    );
    assert!(!frozen, "the RGB canvas samples a paused (covered) wallpaper: the LEDs stop animating");
}

#[test]
fn a_covered_sampled_wallpaper_is_rendered_into_the_canvas() {
    let mut f = Fixture::new(
        "[wallpaper]\nenabled = true\nfps = 24\n[rgb]\nenabled = true\nfps = 60\nsource = \"wallpaper\"\nsample_monitor = 1\n",
    );
    let _ = f.input(Input::Daemon(DaemonUpdate::State { event: "state".into(), state: Box::new(snapshot(true, 0)) }));
    let plan = f.plan().clone();
    let Some(CanvasSource::Proxy(proxy)) = plan.canvas() else { panic!("{:?}", plan.canvas()) };
    let surface = &plan.surfaces[1];
    assert!(surface.paused && !surface.rgb_sample, "the paused surface is not read back");
    assert_eq!(proxy.key, surface.key);
    assert!(Arc::ptr_eq(&proxy.program, program(surface)), "the same program (compiled once)");
    assert_eq!(proxy.params, surface.params);
    // The wallpaper renders at its own rate (aurora caps it at 20 fps).
    assert_eq!((proxy.fps, proxy.monitor_index, proxy.surface, proxy.region), (20, 1, [1920, 1080], FULL_REGION));
    assert_eq!(f.status()["rgb"]["effective_source"], "wallpaper-offscreen");
    // Uncovered: back to sampling the live frames.
    let _ = f.input(Input::Daemon(DaemonUpdate::State { event: "state".into(), state: Box::new(snapshot(false, 0)) }));
    assert!(matches!(f.plan().canvas(), Some(CanvasSource::Wallpaper { .. })));
    assert!(f.plan().surfaces[1].rgb_sample);
    // Paused for another reason (manual pause): the LEDs keep animating too.
    f.ok(FxRequest::SetPaused { paused: true });
    assert!(matches!(f.plan().canvas(), Some(CanvasSource::Proxy(_))));
    // An audio reactive wallpaper keeps the capture running for the LEDs.
    f.ok(FxRequest::SetWallpaper { monitor: Some(1), name: "spectrum".into() });
    assert_eq!(f.service.emitted.audio, Some(true));
}

#[test]
fn a_spanned_wallpaper_proxy_keeps_the_sampled_region() {
    let mut f = Fixture::new(
        "[wallpaper]\nenabled = true\nspan = true\n[rgb]\nenabled = true\nsource = \"wallpaper\"\nsample_monitor = 1\n",
    );
    f.ok(FxRequest::SetPaused { paused: true });
    let Some(CanvasSource::Proxy(proxy)) = f.plan().canvas() else { panic!() };
    assert_eq!(
        (proxy.key.clone(), proxy.surface, proxy.region),
        (SurfaceKey::Span, [3840, 1080], [0.5, 0.0, 0.5, 1.0])
    );
}

#[test]
fn shaders_get_the_workspace_of_their_monitor() {
    let mut f = Fixture::new("[wallpaper]\nenabled = true\n[rgb]\nenabled = true\n");
    let ws = |f: &Fixture| f.plan().surfaces.iter().map(|s| s.workspace).collect::<Vec<_>>();
    assert!(ws(&f).iter().all(|w| *w == WorkspaceInputs::default()), "nothing known without the window manager");
    let _ = f.input(Input::Daemon(DaemonUpdate::State { event: "state".into(), state: Box::new(snapshot(false, 0)) }));
    assert_eq!(ws(&f)[1], WorkspaceInputs { index: 0, count: 4, changed: None }, "no switch seen yet");
    let t0 = f.now;
    f.now += std::time::Duration::from_secs(5);
    let mut snap = snapshot(false, 0);
    snap.monitors[1].focused_workspace = 2;
    let _ = f.input(Input::Daemon(DaemonUpdate::State { event: "workspace".into(), state: Box::new(snap) }));
    let w = ws(&f);
    assert_eq!(w[0], WorkspaceInputs { index: 0, count: 4, changed: None }, "monitor A did not switch");
    assert_eq!(w[1], WorkspaceInputs { index: 2, count: 4, changed: Some(t0 + std::time::Duration::from_secs(5)) });
    // Effects get the focused monitor's (B, index 1).
    let Some(CanvasSource::Effect { workspace, .. }) = f.plan().canvas() else { panic!() };
    assert_eq!(*workspace, w[1]);
    assert_eq!(f.status()["wallpaper"]["monitors"][1]["workspace"], 2);
}

#[derive(Clone)]
struct FakeClock(Arc<std::sync::Mutex<LocalTime>>);

impl FakeClock {
    fn at(h: u32, m: u32) -> Self {
        Self(Arc::new(std::sync::Mutex::new(LocalTime::from_civil(2026, 10, 14, (h * 60 + m) * 60_000).unwrap())))
    }

    fn set(&self, h: u32, m: u32) {
        *self.0.lock().unwrap() = LocalTime::from_civil(2026, 10, 14, (h * 60 + m) * 60_000).unwrap();
    }
}

impl LocalClock for FakeClock {
    fn now(&self) -> LocalTime {
        *self.0.lock().unwrap()
    }

    fn until(&self, at: crate::playlist::WallTime) -> std::time::Duration {
        self.now().wall.until(at)
    }
}

#[test]
fn schedules_choose_wallpapers_by_time_and_rotate_playlists() {
    let text = "[wallpaper]\nenabled = true\ndefault = \"gradient\"\n\
                [[wallpaper.monitors]]\nmonitor = 0\nwallpaper = \"starfield\"\n\
                [[wallpaper.schedule]]\nmonitor = 1\nfrom = \"07:00\"\nto = \"19:00\"\nwallpaper = \"waves\"\n\
                [[wallpaper.schedule]]\nfrom = \"22:00\"\nto = \"06:00\"\nplaylist = [\"nebula\", \"plasma\"]\ninterval_minutes = 30\n";
    let mut f = Fixture::new(text);
    let clock = FakeClock::at(12, 0);
    f.service.set_clock(Box::new(clock.clone()));
    let _ = f.input(Input::Tick);
    assert_eq!(f.names(), ["starfield", "waves"], "monitor 0 has no matching entry: its own assignment");
    assert_eq!(f.status()["wallpaper"]["monitors"][1]["schedule"], 0);
    // The next change is the end of the day range, seven hours ahead.
    let wake = f.service.next_wake().unwrap();
    assert!(wake > std::time::Duration::from_secs(7 * 3600) && wake < std::time::Duration::from_secs(7 * 3600 + 1));

    clock.set(19, 0);
    let out = f.input(Input::Tick);
    assert_eq!(f.names(), ["starfield", "gradient"]);
    assert_eq!(events(&out), ["wallpaper-changed"]);
    assert_eq!(f.service.next_wake().map(|d| d.as_secs()), Some(3 * 3600), "until 22:00");

    // At night both monitors rotate through the playlist, in step.
    clock.set(23, 10);
    let _ = f.input(Input::Tick);
    let night = f.names();
    assert_eq!(night[0], night[1]);
    assert_eq!(f.service.next_wake().map(|d| d.as_secs()), Some(20 * 60), "the next playlist step at 23:30");
    clock.set(23, 30);
    let _ = f.input(Input::Tick);
    assert_ne!(f.names(), night);
    assert!(f.names().iter().all(|n| n == "nebula" || n == "plasma"));

    // A runtime switch wins over the schedule.
    f.ok(FxRequest::SetWallpaper { monitor: None, name: "aurora".into() });
    assert_eq!(f.names(), ["aurora", "aurora"]);
    assert_eq!(f.service.next_wake(), None, "nothing scheduled is shown");
}

#[test]
fn the_screen_source_captures_the_sample_monitor() {
    let mut f = Fixture::new("[rgb]\nenabled = true\nsource = \"screen\"\nsample_monitor = 1\noff_when_idle = false\n");
    let canvas = |f: &Fixture| f.plan().canvas().cloned();
    let expected = |active| CanvasSource::Screen {
        monitor: "B".into(),
        rect: tessera_core::Rect::new(1920, 0, 1920, 1080),
        active,
    };
    assert_eq!(canvas(&f), Some(expected(true)));
    assert!(!f.plan().needs_gpu(), "capture uses its own device; no render device is needed");
    assert_eq!(f.status()["rgb"]["effective_source"], "screen");
    // Nothing to capture while locked: the last picture stays.
    let _ = f.input(Input::System(SystemUpdate::Locked(true)));
    assert_eq!(canvas(&f), Some(expected(false)));
    // With off_when_idle (the default) the LEDs go off instead.
    let _ = f.input(Input::Config(Ok(Box::new(config("[rgb]\nenabled = true\nsource = \"screen\"\n")))));
    assert_eq!(canvas(&f), None);
    assert_eq!(f.status()["rgb"]["off_reason"], "locked");
    let _ = f.input(Input::System(SystemUpdate::Locked(false)));
    assert!(matches!(canvas(&f), Some(CanvasSource::Screen { active: true, .. })));
}

#[test]
fn repeated_gpu_losses_disable_rendering_until_resume() {
    let mut f = Fixture::new("[wallpaper]\nenabled = true\n[rgb]\nenabled = true\n");
    let epoch = f.plan().gpu_epoch;
    let disabled = |epoch| Input::Gpu(GpuNotice::Disabled { reason: "lost 3 times".into(), epoch });
    let out = f.input(disabled(epoch));
    assert_eq!(events(&out)[0], "gpu-disabled", "followed by the changes it causes");
    assert!(f.plan().surfaces.is_empty() && f.plan().canvas().is_none(), "no GPU work");
    assert!(!f.service.emitted.windows.unwrap().enabled, "the static wallpaper is shown again");
    assert_eq!(f.status()["gpu"]["disabled"], "lost 3 times");
    assert_eq!(f.status()["rgb"]["off_reason"], "gpu-disabled");
    let (response, _) = f.request(FxRequest::SetPaused { paused: false });
    let Response::Ok { message: Some(message) } = response else { panic!("{response:?}") };
    assert!(message.contains("enabled again"), "{message}");
    assert_eq!(f.plan().surfaces.len(), 2);
    assert!(f.service.emitted.windows.unwrap().enabled);
    assert_eq!(f.plan().gpu_epoch, epoch + 1, "the render thread lifts its lockout and quarantine");
    assert_eq!(f.status()["gpu"]["disabled"], Value::Null);
    // A notice the render thread sent before it applied the resume is outdated.
    let out = f.input(disabled(epoch));
    assert!(events(&out).is_empty() && f.plan().surfaces.len() == 2, "{:?}", events(&out));
}

/// The lockout ends by itself (or when the GPUs change): the render thread says so and
/// everything comes back without a `resume` (and without lifting the quarantine).
#[test]
fn gpu_work_resumes_when_the_lockout_ends() {
    let mut f = Fixture::new("[wallpaper]\nenabled = true\n[rgb]\nenabled = true\n");
    let epoch = f.plan().gpu_epoch;
    let _ = f.input(Input::Gpu(GpuNotice::Disabled { reason: "paused for 10 minutes".into(), epoch }));
    assert!(f.plan().surfaces.is_empty());
    let out = f.input(Input::Gpu(GpuNotice::Enabled { epoch }));
    assert_eq!(events(&out)[0], "gpu-enabled", "followed by the changes it causes");
    assert_eq!(f.plan().surfaces.len(), 2);
    assert!(f.plan().canvas().is_some());
    assert!(f.service.emitted.windows.unwrap().enabled);
    assert_eq!(f.plan().gpu_epoch, epoch, "the quarantine stays");
    assert_eq!(f.status()["gpu"]["disabled"], Value::Null);
    // Reported once; an outdated one is ignored.
    assert!(events(&f.input(Input::Gpu(GpuNotice::Enabled { epoch }))).is_empty());
    let _ = f.input(Input::Gpu(GpuNotice::Disabled { reason: "x".into(), epoch }));
    assert!(events(&f.input(Input::Gpu(GpuNotice::Enabled { epoch: epoch + 7 }))).is_empty());
    assert!(f.plan().surfaces.is_empty());
}

#[test]
fn render_height_limit_and_epoch_are_planned() {
    let f = Fixture::new("[wallpaper]\nenabled = true\nmax_render_height = 1440\n");
    assert_eq!(f.plan().max_render_height, 1440);
    let f = Fixture::new(ENABLED);
    assert_eq!(f.plan().max_render_height, 1080, "the default caps 4K at 1080p");
}

#[test]
fn scenes_render_their_background_with_image_layers() {
    let mut f = Fixture::new(
        "[wallpaper]\nenabled = true\ndefault = \"lake\"\n\
         [wallpaper.params.plasma]\nspeed = 2\n\
         [wallpaper.scenes.lake]\nbackground = \"plasma\"\nparams = { scale = 3 }\n\
         parallax = { strength = 0.05, invert = true }\n\
         [[wallpaper.scenes.lake.layers]]\nimage = \"fg.png\"\ndepth = 0.5\n\
         [[wallpaper.scenes.lake.layers]]\nimage = \"\"\n\
         [wallpaper.scenes.empty]\nbackground = \"waves\"\n\
         [[wallpaper.monitors]]\nmonitor = 1\nwallpaper = \"empty\"\n",
    );
    assert_eq!(f.names(), ["plasma", "waves"], "scenes render their background package");
    let plan = f.plan().clone();
    let layers = plan.surfaces[0].layers.as_ref().expect("monitor 0 shows the scene's layers");
    assert_eq!(layers.scene, "lake");
    assert!(layers.parallax.invert && (layers.parallax.strength - 0.05).abs() < 1e-6);
    assert_eq!(layers.layers.len(), 1, "layers without an image are left out");
    assert_eq!(layers.layers[0].depth, 0.5);
    assert_eq!(layers.fps, 30, "layers move at [wallpaper] fps");
    assert_eq!(plan.surfaces[0].fps, 30, "plasma has no own cap");
    // Relative image paths are relative to the configuration file's directory.
    assert_eq!(layers.layers[0].image, tessera_config::paths::config_dir().join("fg.png"));
    assert!(plan.surfaces[1].layers.is_none(), "a scene without layers is just its background");
    // Parameters: [wallpaper.params.plasma], then the scene's own.
    assert_eq!(plan.surfaces[0].params[0][0], 2.0, "speed from wallpaper.params.plasma");
    assert_eq!(plan.surfaces[0].params[1][0], 3.0, "scale from the scene");

    let status = f.status();
    assert_eq!(status["wallpaper"]["monitors"][0]["scene"], "lake");
    assert_eq!(status["wallpaper"]["monitors"][0]["wallpaper"], "plasma");
    assert_eq!(status["wallpaper"]["monitors"][1]["scene"], Value::Null);

    // Scenes can be chosen at runtime like packages.
    f.ok(FxRequest::SetWallpaper { monitor: Some(1), name: "lake".into() });
    assert!(f.plan().surfaces.iter().all(|s| s.layers.is_some()));
    let error = f.error(FxRequest::SetWallpaper { monitor: None, name: "nope".into() });
    assert!(error.contains("lake (scene)"), "{error}");

    // Editing the scene changes the plan (the render thread reloads what changed); absolute
    // paths stay, and the file's modification time identifies its version.
    f.tmp.write("pictures/fg.png", "png");
    let image = f.tmp.path().join("pictures").join("fg.png");
    let text = format!(
        "[wallpaper]\nenabled = true\ndefault = \"lake\"\n[wallpaper.scenes.lake]\nbackground = \"plasma\"\n\
         [[wallpaper.scenes.lake.layers]]\nimage = '{}'\nopacity = 0.5\n",
        image.display()
    );
    let out = f.input(Input::Config(Ok(Box::new(config(&text)))));
    let plan = out.plan.expect("a new plan");
    let layers = plan.surfaces[0].layers.as_ref().unwrap();
    assert_eq!(layers.layers[0].image, image);
    assert_eq!(layers.layers[0].opacity, 0.5);
    assert!(layers.modified[0].is_some(), "the file exists");
    assert!(f.plan().surfaces[0].layers.as_ref().unwrap().images().all(|(p, m)| p == image && m.is_some()));
}

#[test]
fn widgets_are_planned_on_their_monitors() {
    let mut f = Fixture::new(
        "[wallpaper]\nenabled = true\ndefault = \"plasma\"\n\
         [[wallpaper.widgets]]\nkind = \"audio-trace\"\nname = \"Pulse\"\n\
         [[wallpaper.widgets]]\nkind = \"audio-trace\"\nmonitors = [\"monitor b\"]\ncolor = \"#ff0000\"\n\
         [[wallpaper.widgets]]\nkind = \"audio-trace\"\nenabled = false\n",
    );
    let plan = f.plan().clone();
    let on = |i: usize| plan.surfaces[i].widgets.iter().map(|w| w.index).collect::<Vec<_>>();
    assert_eq!(on(0), [0], "monitor A: the widget for every monitor");
    assert_eq!(on(1), [0, 1], "monitor B (matched by name) also shows the second; the disabled one nowhere");
    let w = &plan.surfaces[1].widgets[1];
    assert_eq!((w.monitor, w.area, w.scale), (1, [0.0, 0.0, 1920.0, 1080.0], 1.0));
    assert_eq!((plan.surfaces[0].widget_fps, plan.surfaces[0].widget_audio), (30, true));
    assert_eq!(f.service.emitted.audio, Some(true), "plasma is not audio reactive, the trace is");

    // The status lists them per monitor (the render thread reports their state).
    let status = f.status();
    let widgets = &status["wallpaper"]["monitors"][1]["widgets"];
    assert_eq!(widgets[0]["name"], "Pulse");
    assert_eq!(widgets[1]["name"], "audio-trace #2");
    assert_eq!(widgets[1]["kind"], "audio-trace");
    assert_eq!(widgets[1]["state"], Value::Null, "not rendered yet");
    let info = RuntimeInfo {
        telemetry: Telemetry {
            surfaces: vec![SurfaceTelemetry {
                key: SurfaceKey::Monitor("B".into()),
                width: 1920,
                height: 1080,
                fps: 30.0,
                frame_ms: 0.4,
                gpu_ms: None,
                frames: 10,
                layer_errors: Vec::new(),
                widgets: vec![crate::widgets::WidgetTelemetry {
                    index: 1,
                    monitor: 1,
                    state: tessera_config::trace::TraceState::Drawing,
                    samples: 400,
                    problem: None,
                    source_error: None,
                }],
                media: None,
            }],
            ..Telemetry::default()
        },
        ..RuntimeInfo::default()
    };
    let status = f.service.status(&info);
    let widget = &status["wallpaper"]["monitors"][1]["widgets"][1];
    assert_eq!((&widget["state"], &widget["points"]), (&json!("drawing"), &json!(400)));
    let _ = f.input(Input::Audio(AudioStatus::Error { message: "no render device".into() }));
    let status = f.service.status(&info);
    assert_eq!(status["wallpaper"]["monitors"][1]["widgets"][1]["audio_problem"], "no audio: no render device");

    // A paused wallpaper pauses its widgets (and audio capture).
    let out = f.ok(FxRequest::SetPaused { paused: true });
    assert_eq!(out.audio, Some(false));
    assert_eq!(f.status()["wallpaper"]["monitors"][0]["widgets"][0]["state"], "paused");
}

/// Lyrics widgets are planned like the trace, start the lyrics source (one for all of them,
/// one query per distinct setting) without audio capture, pause it with their surfaces and stop
/// it when the last one goes.
#[test]
fn lyrics_widgets_run_the_lyrics_source() {
    use tessera_lyrics::LyricsQuery;
    let text = "[wallpaper]\nenabled = true\ndefault = \"plasma\"\n\
                [[wallpaper.widgets]]\nkind = \"lyrics\"\nmonitors = [\"monitor b\"]\noffset_ms = 300\n\
                [[wallpaper.widgets]]\nkind = \"lyrics\"\nonline = false\n\
                [[wallpaper.widgets]]\nkind = \"lyrics\"\nenabled = false\nlyrics_dir = 'D:\\Lyrics'\n";
    let mut f = Fixture::new(text);
    let plan = f.plan().clone();
    let on = |i: usize| plan.surfaces[i].widgets.iter().map(|w| (w.index, w.widget.kind)).collect::<Vec<_>>();
    let lyrics = tessera_config::widget::WidgetKind::Lyrics;
    assert_eq!(on(0), [(1, lyrics)], "monitor A: the widget for every monitor; the disabled one nowhere");
    assert_eq!(on(1), [(0, lyrics), (1, lyrics)], "monitor B also shows the first");
    assert_eq!(f.service.emitted.audio, Some(false), "lyrics need no audio capture");
    let run = f.service.emitted.lyrics.clone().flatten().expect("the lyrics source runs");
    let mut queries = vec![LyricsQuery::new(None, None, Some(false)), LyricsQuery::new(Some(300), None, None)];
    queries.sort();
    assert_eq!(run.plan.queries, queries, "the disabled widget asks for nothing");
    assert_eq!((run.plan.interval, run.paused), (crate::lyrics::READ_INTERVAL, false));

    // P9v9-N3: a lyrics widget the render thread cannot draw is `unavailable`, with the reason.
    let telemetry = |problem: Option<&str>| RuntimeInfo {
        telemetry: Telemetry {
            surfaces: vec![SurfaceTelemetry {
                key: SurfaceKey::Monitor("A".into()),
                width: 1920,
                height: 1080,
                fps: 30.0,
                frame_ms: 0.4,
                gpu_ms: None,
                frames: 10,
                layer_errors: Vec::new(),
                widgets: vec![crate::widgets::WidgetTelemetry {
                    index: 1,
                    monitor: 0,
                    state: tessera_config::trace::TraceState::Drawing,
                    samples: 0,
                    problem: problem.map(str::to_owned),
                    source_error: None,
                }],
                media: None,
            }],
            ..Telemetry::default()
        },
        ..RuntimeInfo::default()
    };
    let widget = f.service.status(&telemetry(None))["wallpaper"]["monitors"][0]["widgets"][0].clone();
    assert_eq!((&widget["state"], &widget["problem"]), (&json!("drawing"), &Value::Null));
    let widget =
        f.service.status(&telemetry(Some("lyrics: no font")))["wallpaper"]["monitors"][0]["widgets"][0].clone();
    assert_eq!((&widget["state"], &widget["problem"]), (&json!("unavailable"), &json!("lyrics: no font")));

    // A paused wallpaper pauses the source; resumed, it reads again.
    let out = f.ok(FxRequest::SetPaused { paused: true });
    assert_eq!(out.lyrics.flatten().map(|r| r.paused), Some(true));
    let out = f.ok(FxRequest::SetPaused { paused: false });
    assert_eq!(out.lyrics.flatten().map(|r| r.paused), Some(false));

    // Without enabled lyrics widgets it stops.
    let out =
        f.input(Input::Config(Ok(Box::new(config(&text.replace("kind = \"lyrics\"\n", "kind = \"audio-trace\"\n"))))));
    assert_eq!(out.lyrics, Some(None));
    assert_eq!(out.audio, Some(true));
}

/// Status tiles are planned like the other widgets, start the tile source (one query per
/// distinct system) without audio capture, pause it with their surfaces, report the error of
/// their system and stop it when the last one goes.
#[test]
fn status_tiles_run_the_tile_source() {
    let text = "[wallpaper]\nenabled = true\ndefault = \"plasma\"\n\
                [[wallpaper.widgets]]\nkind = \"gatus\"\nurl = \"https://gatus.example.internal\"\n\
                [[wallpaper.widgets]]\nkind = \"argocd\"\nurl = \"https://argo.example.internal\"\n\
                token = \"credman:tessera/argocd\"\nmonitors = [\"monitor b\"]\n\
                [[wallpaper.widgets]]\nkind = \"komodo\"\nurl = \"https://k.example.internal\"\nenabled = false\n";
    let mut f = Fixture::new(text);
    assert_eq!(f.service.emitted.audio, Some(false), "tiles need no audio capture");
    let run = f.service.emitted.homelab.clone().flatten().expect("the tile source runs");
    let kinds: Vec<&str> = run.queries.iter().map(|q| q.kind.as_str()).collect();
    assert_eq!((kinds, run.paused), (vec!["gatus", "argocd"], false), "the gatus tile on both monitors asks once");

    let telemetry = |source_error: Option<&str>| RuntimeInfo {
        telemetry: Telemetry {
            surfaces: vec![SurfaceTelemetry {
                key: SurfaceKey::Monitor("A".into()),
                width: 1920,
                height: 1080,
                fps: 30.0,
                frame_ms: 0.4,
                gpu_ms: None,
                frames: 10,
                layer_errors: Vec::new(),
                widgets: vec![crate::widgets::WidgetTelemetry {
                    index: 0,
                    monitor: 0,
                    state: tessera_config::trace::TraceState::Drawing,
                    samples: 0,
                    problem: None,
                    source_error: source_error.map(str::to_owned),
                }],
                media: None,
            }],
            ..Telemetry::default()
        },
        ..RuntimeInfo::default()
    };
    let widget = f.service.status(&telemetry(Some("/api/v1/endpoints/statuses: HTTP 502")))["wallpaper"]["monitors"][0]
        ["widgets"][0]
        .clone();
    assert_eq!(
        (&widget["kind"], &widget["state"], &widget["source_error"]),
        (&json!("gatus"), &json!("drawing"), &json!("/api/v1/endpoints/statuses: HTTP 502"))
    );

    let out = f.ok(FxRequest::SetPaused { paused: true });
    assert_eq!(out.homelab.flatten().map(|r| r.paused), Some(true));
    let out = f.ok(FxRequest::SetPaused { paused: false });
    assert_eq!(out.homelab.flatten().map(|r| r.paused), Some(false));

    let out = f.input(Input::Config(Ok(Box::new(config("[wallpaper]\nenabled = true\ndefault = \"plasma\"\n")))));
    assert_eq!(out.homelab, Some(None));
}

#[test]
fn spanned_wallpapers_draw_widgets_in_each_monitor_area() {
    let f = Fixture::new(
        "[wallpaper]\nenabled = true\nspan = true\n\
         [[wallpaper.widgets]]\nkind = \"audio-trace\"\n\
         [[wallpaper.widgets]]\nkind = \"audio-trace\"\nmonitors = [\"primary\"]\n",
    );
    let surface = &f.plan().surfaces[0];
    assert_eq!(surface.key, SurfaceKey::Span);
    let placed: Vec<(usize, usize, [f32; 4])> = surface.widgets.iter().map(|w| (w.index, w.monitor, w.area)).collect();
    assert_eq!(
        placed,
        [(0, 0, [0.0, 0.0, 1920.0, 1080.0]), (1, 0, [0.0, 0.0, 1920.0, 1080.0]), (0, 1, [1920.0, 0.0, 1920.0, 1080.0])]
    );
}

#[test]
fn widgets_follow_configuration_changes() {
    let mut f = Fixture::new(ENABLED);
    assert!(f.plan().surfaces.iter().all(|s| s.widgets.is_empty()));
    assert_eq!(f.service.emitted.audio, Some(false), "aurora does not listen");
    let out = f.input(Input::Config(Ok(Box::new(config(
        "[wallpaper]\nenabled = true\n[[wallpaper.widgets]]\nkind = \"audio-trace\"\nmonitors = [1]\nspeed = 0.5\n",
    )))));
    let plan = out.plan.expect("a new plan");
    assert!(plan.surfaces[0].widgets.is_empty());
    assert_eq!(plan.surfaces[1].widgets[0].widget.speed, 0.5);
    assert_eq!(out.audio, Some(true));
    let out = f.input(Input::Config(Ok(Box::new(config(
        "[wallpaper]\nenabled = true\naudio = false\n[[wallpaper.widgets]]\nkind = \"audio-trace\"\n",
    )))));
    assert_eq!(out.audio, Some(false), "audio = false turns capture off for widgets as well");
    let plan = out.plan.expect("a new plan");
    assert!(plan.surfaces.iter().all(|s| !s.widget_audio), "the widgets do not wait for audio either");
    let status = f.status();
    assert_eq!(
        status["wallpaper"]["monitors"][0]["widgets"][0]["audio_problem"],
        "audio capture is off ([wallpaper] audio = false)"
    );
}

/// The controller never waits for an image or video file (P11v2-M1 on the controller): the
/// version of a video on a network drive that is away is found out by a helper, here with a
/// check that blocks until the test lets it go. The plan is decided at once; once the helper
/// sees the file replaced, the next decision ([`Input::FilesChanged`]) gives it a new plan.
#[test]
fn deciding_never_waits_for_media_files() {
    use std::sync::Mutex;
    use std::sync::mpsc;
    use std::time::{Duration, SystemTime};

    // A UNC path is absolute only on Windows; elsewhere the same share is a mounted folder
    // (a relative path would be resolved next to the configuration).
    #[cfg(windows)]
    const VIDEO: &str = r"\\nas\away\sea.mp4";
    #[cfg(not(windows))]
    const VIDEO: &str = "/mnt/nas/away/sea.mp4";
    let mut f = Fixture::new(&format!(
        "[wallpaper]\nenabled = true\ndefault = \"clip\"\n\
         [wallpaper.scenes.clip]\nbackground = {{ video = '{VIDEO}' }}\n",
    ));
    let time = |s: u64| Some(SystemTime::UNIX_EPOCH + Duration::from_secs(s));
    let mtime = Arc::new(Mutex::new(time(1)));
    let current = Arc::clone(&mtime);
    let (release, gate) = mpsc::channel::<()>();
    let gate = Mutex::new(gate);
    let (enter, entered) = mpsc::channel::<()>();
    let enter = Mutex::new(enter);
    let (changed, changes) = mpsc::channel::<()>();
    let changed = Mutex::new(changed);
    f.service.versions = FileVersions::spawn(
        move |_| {
            enter.lock().unwrap().send(()).unwrap();
            let _ = gate.lock().unwrap().recv_timeout(Duration::from_secs(10));
            *current.lock().unwrap()
        },
        move || changed.lock().unwrap().send(()).unwrap(),
    )
    .unwrap();
    let key = |f: &Fixture| f.plan().surfaces[0].media.as_ref().map(|m| m.key.clone()).unwrap();
    let t = Instant::now();
    let _ = f.input(Input::Tick);
    let _ = f.input(Input::Tick);
    assert!(t.elapsed() < Duration::from_millis(200), "the decision waited {:?}", t.elapsed());
    assert_eq!(key(&f), (PathBuf::from(VIDEO), None));
    // The first answer is no change; the file is replaced afterwards.
    entered.recv_timeout(Duration::from_secs(10)).unwrap();
    release.send(()).unwrap();
    // The next decision asks again once the first check is done.
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let _ = f.input(Input::Tick);
        if entered.recv_timeout(Duration::from_millis(20)).is_ok() || Instant::now() > deadline {
            break;
        }
    }
    assert!(changes.try_recv().is_err(), "the first check is no change");
    *mtime.lock().unwrap() = time(2);
    release.send(()).unwrap();
    changes.recv_timeout(Duration::from_secs(10)).unwrap();
    let out = f.input(Input::FilesChanged);
    assert!(out.plan.is_some(), "a replaced file gets a new plan");
    assert_eq!(key(&f).1, time(2));
}

/// Only requests that name or list packages wait for a scan, and not when the machine policy
/// refuses them anyway; before the first scan `wallpaper set` says that it appears later.
#[test]
fn only_requests_that_can_use_a_scan_wait_for_it() {
    let tmp = TempDir::new("service-scan-for");
    let user = tmp.path().join("user");
    let search: SearchFn =
        Arc::new(move |kind, _extra| vec![SearchDir { path: user.join(kind.dir_name()), origin: Origin::User }]);
    let mut service =
        Service::new(&config("[wallpaper]\nenabled = true\n"), PathBuf::from("tessera.toml"), None, search);
    let (post, _inputs) = crossbeam_channel::unbounded::<Input>();
    service.work_in_background(move |input| {
        let _ = post.send(input);
    });
    let set = FxRequest::SetWallpaper { monitor: None, name: "plasma".into() };
    assert!(service.scan_for(&FxRequest::ListWallpapers).is_some());
    assert!(service.scan_for(&set).is_some());
    assert!(service.scan_for(&FxRequest::Status).is_none());
    let (response, _) = service.request(set.clone(), &RuntimeInfo::default());
    match response {
        Response::Ok { message: Some(m) } => assert!(m.contains("appears once the package directories"), "{m}"),
        other => panic!("{other:?}"),
    }
    service.set_locked_keys(vec!["wallpaper".into()]);
    assert!(service.scan_for(&set).is_none(), "a refused request is answered at once");
    assert!(service.scan_for(&FxRequest::ListWallpapers).is_some());
}
