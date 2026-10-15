//! Review phase 7, attempt 5 (`docs/reviews/phase-7-attempt-5.md`): the flag that calls off the
//! grace exit (P7v4-N1 fix, `SessionEnd::cancel_close`) through the application, and its
//! interaction with the end of the session.
//!
//! To run: copy to `crates/settings/src/ui/review_p7a5.rs`, add `#[cfg(test)] mod review_p7a5;`
//! next to `mod review_p7a4;` in `crates/settings/src/ui/mod.rs`, then
//! `cargo +1.97.0 test -p tessera-settings --lib ui::review_p7a5`. Remove both afterwards.
//!
//! Like `review_p7a4`, the application runs headless; no end session message is sent to any
//! window, the tests call `SessionEnd` the way the hidden window's thread does. The worker's IPC
//! stays in the test's own namespace (`backend::ipc`), the sign-in entry is kept in memory.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use eframe::egui::{self, ViewportCommand, ViewportEvent, ViewportId};
use tessera_common::autostart::{MemoryRunKey, Target};
use tessera_common::end_session::EndSession;

use super::widgets::CaptureTarget;
use super::{App, Startup};
use crate::autostart::Autostart;
use crate::backend::config::{Layers, schema_json};
use crate::document::Document;
use crate::keypath::KeyPath;
use crate::schema::Schema;
use crate::session_end::SessionEnd;
use crate::storage::{DiskState, Fingerprint};
use crate::strings as s;

const FILE: &str = "[hotkeys.bindings]\n\"alt+h\" = \"focus left\"\n";

fn app(ctx: &egui::Context) -> App {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    let path = std::env::temp_dir().join(format!("tessera-settings-p7a5-{}-{n}.toml", std::process::id()));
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

fn frame(app: &mut App, ctx: &egui::Context, close: bool) -> Vec<ViewportCommand> {
    let mut input = egui::RawInput::default();
    if close {
        input.viewports.entry(ViewportId::ROOT).or_default().events.push(ViewportEvent::Close);
    }
    let mut frame = eframe::Frame::_new_kittest();
    let output = ctx.run(input, |ctx| eframe::App::update(app, ctx, &mut frame));
    output.viewport_output.get(&ViewportId::ROOT).map(|v| v.commands.clone()).unwrap_or_default()
}

fn type_a_key_combination(app: &mut App) {
    let key = KeyPath::parse("key-h");
    app.state.buffers.insert(key.clone(), "alt+j".to_owned());
    app.state.typed_keys.insert(
        key,
        (CaptureTarget::BindingKey(KeyPath::parse("hotkeys.bindings"), "alt+h".into()), "alt+h".to_owned()),
    );
}

/// The installer is told yes, the UI thread refuses (late), and the installer asks again.
fn refuse_late(app: &mut App, ctx: &egui::Context) {
    let _ = frame(app, ctx, false);
    assert!(app.session_end.query(EndSession::CloseApp));
    assert!(app.session_end.end(EndSession::CloseApp));
    type_a_key_combination(app);
    assert!(frame(app, ctx, false).contains(&ViewportCommand::Close));
    let commands = frame(app, ctx, true);
    assert!(commands.contains(&ViewportCommand::CancelClose), "{commands:?}");
    assert!(app.doc.is_dirty());
    assert!(!app.session_end.may_exit_now());
}

/// The full flow the review asked about: installer request → refusal by the UI thread → the
/// change is gone (here: undone, which leaves the document as clean as a save) → the installer
/// retries → the window closes and the grace exit is armed again.
#[test]
fn ok_refuse_then_clean_then_retry_closes_the_window() {
    let ctx = egui::Context::default();
    let mut app = app(&ctx);
    refuse_late(&mut app, &ctx);
    assert!(app.doc.undo(), "the stored key combination can be undone");
    let _ = frame(&mut app, &ctx, false);
    assert!(!app.doc.is_dirty(), "clean again");
    assert!(!app.session_end.may_exit_now(), "still called off: the window stays until the user closes it");
    // The installer retries (Retry in the files-in-use dialog).
    assert!(app.session_end.query(EndSession::CloseApp), "clean: the installer is told yes");
    assert!(app.session_end.end(EndSession::CloseApp));
    assert!(app.session_end.may_exit_now(), "the retry arms the exit again");
    assert!(frame(&mut app, &ctx, false).contains(&ViewportCommand::Close), "installer_requests sends Close");
    let commands = frame(&mut app, &ctx, true);
    assert!(!commands.contains(&ViewportCommand::CancelClose), "the window closes: {commands:?}");
}

/// A retry while something is still unsaved is refused at once; the flag stays, nothing is armed.
#[test]
fn ok_retry_while_unsaved_is_refused_and_keeps_the_flag() {
    let ctx = egui::Context::default();
    let mut app = app(&ctx);
    refuse_late(&mut app, &ctx);
    let _ = frame(&mut app, &ctx, false);
    assert!(!app.session_end.query(EndSession::CloseApp));
    assert!(!app.session_end.end(EndSession::CloseApp));
    assert!(!app.session_end.may_exit_now());
    let _ = frame(&mut app, &ctx, false);
    assert!(app.notices.iter().any(|n| n.text == s::INSTALLER_WAITS));
}

/// The end of the session (sign-out, shutdown) is not affected by the flag: the answer to
/// `WM_QUERYENDSESSION` is yes, and `WM_ENDSESSION` arms no grace exit (Windows terminates the
/// process when the message returns). Only `CloseApp` ever arms or resets the exit.
#[test]
fn ok_the_flag_does_not_touch_the_end_of_the_session() {
    let state = SessionEnd::new(|| {});
    state.cancel_close();
    state.set_state(true, false);
    assert!(state.query(EndSession::SessionEnd), "a sign-out is never refused, even with unsaved changes");
    assert!(!state.end(EndSession::SessionEnd), "no window close, no grace exit: Windows ends the process");
    assert!(!state.end(EndSession::Cancelled));
    state.set_state(false, false);
    assert!(state.query(EndSession::SessionEnd));
    assert!(!state.end(EndSession::SessionEnd));
    assert!(!state.may_exit_now(), "the flag stays; it matters only for an installer's close");
}

/// The user closing the window after the refusal (with the change still there) is asked; a
/// "close without saving" afterwards closes it although the flag is set (the flag only concerns
/// the grace exit).
#[test]
fn ok_the_user_can_still_close_after_a_refusal() {
    let ctx = egui::Context::default();
    let mut app = app(&ctx);
    refuse_late(&mut app, &ctx);
    let commands = frame(&mut app, &ctx, true);
    assert!(commands.contains(&ViewportCommand::CancelClose));
    assert!(matches!(app.dialog, Some(super::Dialog::ConfirmClose)), "the user is asked, not told about an installer");
    app.allow_close = true;
    let commands = frame(&mut app, &ctx, true);
    assert!(!commands.contains(&ViewportCommand::CancelClose), "{commands:?}");
}
