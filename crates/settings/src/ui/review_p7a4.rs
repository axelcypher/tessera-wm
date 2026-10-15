//! Tests of the follow-up review of phase 7, attempt 4 (`docs/reviews/phase-7-attempt-4.md`):
//! the path of an installer's close through the application (P7v4-N1 and the test gap named in
//! the review): [`SessionEnd`] tells the UI thread to close, `installer_requests` sends `Close`,
//! the next frame's `close_requests` checks again with the current state and, with something
//! unsaved by then, sends `CancelClose`, shows the notice and calls off the exit after the grace
//! period.
//!
//! The application runs headless (an egui context without a window, `eframe::Frame` for tests);
//! the end session messages are not sent to any window, the tests call [`SessionEnd`] the way
//! the hidden window's thread does. The worker's IPC stays in the test's own namespace
//! (`backend::ipc`), and the sign-in entry is kept in memory.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use eframe::egui::{self, ViewportCommand, ViewportEvent, ViewportId};
use tessera_common::autostart::{MemoryRunKey, Target};
use tessera_common::end_session::EndSession;

use super::widgets::CaptureTarget;
use super::{App, Dialog, Startup};
use crate::autostart::Autostart;
use crate::backend::config::{Layers, schema_json};
use crate::document::Document;
use crate::keypath::KeyPath;
use crate::schema::Schema;
use crate::storage::{DiskState, Fingerprint};
use crate::strings as s;

const FILE: &str = "[hotkeys.bindings]\n\"alt+h\" = \"focus left\"\n";

fn app(ctx: &egui::Context) -> App {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    // Never written: nothing is saved in these tests.
    let path = std::env::temp_dir().join(format!("tessera-settings-p7a4-{}-{n}.toml", std::process::id()));
    let disk = DiskState {
        path: path.clone(),
        text: FILE.to_owned(),
        bom: false,
        fingerprint: Fingerprint::of(FILE.as_bytes()),
    };
    let document = Document::open(disk, Arc::new(Schema::new(schema_json())), Arc::new(Layers::builtin_only()));
    let target = Target {
        exe: r"C:\Program Files\Tessera\tessera.exe".into(),
        config: None,
        default_config: r"C:\Users\me\.config\tessera\tessera.toml".into(),
    };
    let autostart = Autostart::new(Box::new(MemoryRunKey::default()), target);
    let startup = Startup { path, config_arg: None, document, load_error: None, page: None };
    App::create(ctx, startup, autostart)
}

/// One frame of the application; `close`: the window was asked to close (what egui-winit
/// reports in the frame after a `Close` command or when the user closes the window). Returns
/// the commands for the window.
fn frame(app: &mut App, ctx: &egui::Context, close: bool) -> Vec<ViewportCommand> {
    let mut input = egui::RawInput::default();
    if close {
        input.viewports.entry(ViewportId::ROOT).or_default().events.push(ViewportEvent::Close);
    }
    let mut frame = eframe::Frame::_new_kittest();
    let output = ctx.run(input, |ctx| eframe::App::update(app, ctx, &mut frame));
    output.viewport_output.get(&ViewportId::ROOT).map(|v| v.commands.clone()).unwrap_or_default()
}

fn told_installer_waits(app: &App) -> bool {
    app.notices.iter().any(|n| n.text == s::INSTALLER_WAITS)
}

/// The user types a new key combination for alt+h into its field (which keeps the focus); it is
/// not stored in the document yet.
fn type_a_key_combination(app: &mut App) {
    let key = KeyPath::parse("key-h");
    app.state.buffers.insert(key.clone(), "alt+j".to_owned());
    app.state.typed_keys.insert(
        key,
        (CaptureTarget::BindingKey(KeyPath::parse("hotkeys.bindings"), "alt+h".into()), "alt+h".to_owned()),
    );
}

/// Nothing unsaved: the installer is told yes, the window closes in the next frame and the
/// grace exit stays armed.
#[test]
fn an_installer_closes_the_window_through_the_app() {
    let ctx = egui::Context::default();
    let mut app = app(&ctx);
    assert!(!frame(&mut app, &ctx, false).contains(&ViewportCommand::Close));
    assert!(app.session_end.query(EndSession::CloseApp));
    assert!(app.session_end.end(EndSession::CloseApp));
    assert!(frame(&mut app, &ctx, false).contains(&ViewportCommand::Close), "installer_requests sends Close");
    let commands = frame(&mut app, &ctx, true);
    assert!(!commands.contains(&ViewportCommand::CancelClose), "the window closes: {commands:?}");
    assert!(!told_installer_waits(&app));
    assert!(app.dialog.is_none());
    assert!(app.session_end.may_exit_now(), "nothing refused: the grace exit may end the process");
}

/// P7v4-N1 and the app path: the installer was told yes with the state of an earlier frame; the
/// UI thread finds a typed key combination before it closes, keeps the window open
/// (`CancelClose`), tells the user and calls off the grace exit. Saving within the grace period
/// then does not end the process.
#[test]
fn the_ui_thread_refuses_and_the_grace_exit_is_called_off() {
    let ctx = egui::Context::default();
    let mut app = app(&ctx);
    let _ = frame(&mut app, &ctx, false);
    // On the hidden window's thread, with the state reported after the last frame (clean).
    assert!(app.session_end.query(EndSession::CloseApp));
    assert!(app.session_end.end(EndSession::CloseApp));
    // Meanwhile the user types a key combination (not reported yet).
    type_a_key_combination(&mut app);
    assert!(frame(&mut app, &ctx, false).contains(&ViewportCommand::Close), "the reported state was clean");
    // The next frame: the window is asked to close; `close_requests` checks the current state.
    let commands = frame(&mut app, &ctx, true);
    assert!(commands.contains(&ViewportCommand::CancelClose), "{commands:?}");
    assert!(app.doc.is_dirty(), "the typed key combination is stored, as when the user closes the window");
    assert!(told_installer_waits(&app), "the user is told that an installer waits");
    assert!(app.dialog.is_none(), "no question: the installer's close is refused, not the user's");
    // The user saves within the grace period: the window stays open all the same.
    app.session_end.set_state(false, false);
    assert!(!app.session_end.may_exit_now(), "the refusal calls off the grace exit");
    // The installer retries and is told yes: the exit is armed again.
    assert!(app.session_end.query(EndSession::CloseApp));
    assert!(app.session_end.end(EndSession::CloseApp));
    assert!(app.session_end.may_exit_now());
}

/// Unsaved changes reported before the installer asks: it is refused at once, the window shows
/// the notice and does not close.
#[test]
fn an_early_refusal_shows_the_notice() {
    let ctx = egui::Context::default();
    let mut app = app(&ctx);
    type_a_key_combination(&mut app);
    let _ = frame(&mut app, &ctx, false);
    assert!(!app.session_end.query(EndSession::CloseApp), "the typed combination is reported as unsaved");
    assert!(!app.session_end.end(EndSession::CloseApp));
    let commands = frame(&mut app, &ctx, false);
    assert!(!commands.contains(&ViewportCommand::Close), "{commands:?}");
    assert!(told_installer_waits(&app));
    assert!(!app.session_end.may_exit_now());
}

/// The user closing the window with a typed key combination is asked, not told about an
/// installer.
#[test]
fn the_user_closing_the_window_is_asked() {
    let ctx = egui::Context::default();
    let mut app = app(&ctx);
    type_a_key_combination(&mut app);
    let _ = frame(&mut app, &ctx, false);
    let commands = frame(&mut app, &ctx, true);
    assert!(commands.contains(&ViewportCommand::CancelClose), "{commands:?}");
    assert!(matches!(app.dialog, Some(Dialog::ConfirmClose)));
    assert!(!told_installer_waits(&app));
}
