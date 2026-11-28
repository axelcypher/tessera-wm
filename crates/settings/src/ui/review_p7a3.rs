//! Tests of the follow-up review of phase 7, attempt 3 (`docs/reviews/phase-7-attempt-3.md`),
//! adopted from `review-tests/phase-7-attempt-3-settings.rs`: the settings application and
//! installers (Restart Manager, V2-M1). None of these tests opens a settings window, talks to
//! Tessera or writes outside the temp directory; the Win32 tests only send messages to the hidden
//! window of this test process.
//!
//! The two tests that failed on the reviewed commit (finding P7v3-N1) were renamed and now check
//! the fixed behaviour:
//! * `installer_keeps_a_key_combination_being_typed` (was
//!   `installer_drops_a_key_combination_being_typed_bug`): a key combination typed into a field
//!   that still has the focus, or a complete new binding that was not added yet, counts as unsaved
//!   for an installer as it does when the window is closed ([`super::unsaved_input`]).
//! * `close_is_rechecked_on_the_ui_thread` (was `close_is_not_rechecked_on_the_ui_thread_bug`):
//!   unsaved changes reported after the installer was told yes keep the window open.
//!
//! Changes against the reviewer's version: the reported state is the one the window reports
//! (`unsaved_input`, instead of the formula of the reviewed commit); the new binding row and an
//! unchanged key field are checked as well. `rm_probe` (ignored) is still driven by
//! `review-tests/phase-7-attempt-3-rm.ps1`.

use std::sync::Arc;

use toml::Value;

use super::hotkeys_page::commit_typed_keys;
use super::unsaved_input;
use super::widgets::{BindingDraft, CaptureTarget, Ctx, Live, UiState};
use crate::backend::config::{Layers, schema_json};
use crate::document::Document;
use crate::keypath::KeyPath;
use crate::raw_text::RawText;
use crate::schema::Schema;
use crate::session_end::SessionEnd;
#[cfg(windows)]
use crate::session_end::restart_arguments;
use crate::storage::{DiskState, Fingerprint};
use tessera_common::end_session::EndSession;
#[cfg(windows)]
use tessera_common::end_session::restart_command_line;

fn doc(text: &str) -> Document {
    let disk = DiskState {
        path: "tessera.toml".into(),
        text: text.to_owned(),
        bom: false,
        fingerprint: Fingerprint::of(text.as_bytes()),
    };
    Document::open(disk, Arc::new(Schema::new(schema_json())), Arc::new(Layers::builtin_only()))
}

const FILE: &str = "[hotkeys.bindings]\n\"alt+h\" = \"focus left\"\n";

/// Asks like an installer, with the state the window reports after a frame; returns whether the
/// window would close.
fn installer_closes(d: &Document, raw: &RawText, state: &UiState) -> bool {
    let session = SessionEnd::new(|| {});
    session.set_state(unsaved_input(d, raw, state), false);
    let agreed = session.query(EndSession::CloseApp);
    let closes = session.end(EndSession::CloseApp);
    agreed && closes && session.take_close()
}

#[test]
fn installer_keeps_a_key_combination_being_typed() {
    let mut d = doc(FILE);
    let raw = RawText::default();
    let live = Live::default();
    let mut state = UiState::default();
    let bindings = KeyPath::parse("hotkeys.bindings");
    // The user is typing a new combination for alt+h; the field still has the focus.
    let key = KeyPath::parse("key-h");
    state.buffers.insert(key.clone(), "alt+j".to_owned());
    state.typed_keys.insert(key, (CaptureTarget::BindingKey(bindings, "alt+h".into()), "alt+h".to_owned()));

    assert!(!installer_closes(&d, &raw, &state), "the typed key combination is not dropped for an installer");

    // What closing the window does first (also for an installer, on the UI thread): store the
    // typed combination, which then is an unsaved change.
    let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
    let invalid = commit_typed_keys(&mut ctx);
    assert!(!invalid);
    assert!(d.is_dirty(), "closing the window asks about it");
    assert!(unsaved_input(&d, &raw, &state));
}

/// A complete new binding that was not added yet would be added when saving or closing the
/// window; an installer does not drop it either. An incomplete one is not part of the
/// configuration (it stays in its row and does not keep the window open).
#[test]
fn installer_keeps_a_complete_new_binding() {
    let d = doc(FILE);
    let raw = RawText::default();
    let bindings = KeyPath::parse("hotkeys.bindings");
    let mut state = UiState::default();
    state.new_bindings.insert(bindings.clone(), BindingDraft { keys: "alt+u".into(), command: "close".into() });
    assert!(unsaved_input(&d, &raw, &state));
    assert!(!installer_closes(&d, &raw, &state));

    state.new_bindings.insert(bindings, BindingDraft { keys: "alt+u".into(), command: String::new() });
    assert!(!unsaved_input(&d, &raw, &state), "an incomplete new binding is not asked about");
    assert!(installer_closes(&d, &raw, &state));
}

/// A key combination typed back to what the field showed loses nothing.
#[test]
fn an_unchanged_key_field_is_not_unsaved() {
    let d = doc(FILE);
    let raw = RawText::default();
    let mut state = UiState::default();
    let key = KeyPath::parse("key-h");
    state.buffers.insert(key.clone(), "alt+h".to_owned());
    state.typed_keys.insert(
        key,
        (CaptureTarget::BindingKey(KeyPath::parse("hotkeys.bindings"), "alt+h".into()), "alt+h".to_owned()),
    );
    assert!(!unsaved_input(&d, &raw, &state));
    assert!(installer_closes(&d, &raw, &state));
}

#[test]
fn close_is_rechecked_on_the_ui_thread() {
    let session = SessionEnd::new(|| {});
    // End of frame N-1: nothing unsaved.
    session.set_state(false, false);
    // During frame N the user changes a value; meanwhile the installer's messages arrive on the
    // end session thread and see the state of frame N-1.
    assert!(session.query(EndSession::CloseApp));
    assert!(session.end(EndSession::CloseApp));
    // End of frame N: the change is reported.
    session.set_state(true, false);
    // Frame N+1, `installer_requests`: the window stays open and the user is told.
    assert!(!session.may_exit_now(), "the grace exit is safe: it re-reads the state");
    assert!(!session.take_close(), "the close must not happen with unsaved changes reported by now");
    assert!(session.take_refused(), "the user is told that an installer waits");
}

#[test]
fn unsaved_document_refuses_and_saving_blocks_the_grace_exit() {
    let mut d = doc("[general]\n");
    let raw = RawText::default();
    let state = UiState::default();
    let session = SessionEnd::new(|| {});
    session.set_state(unsaved_input(&d, &raw, &state), false);
    assert!(session.query(EndSession::CloseApp), "nothing unsaved yet");
    assert!(d.set(&KeyPath::parse("general.focus_follows_mouse"), Value::Boolean(true)).is_ok());
    assert!(d.is_dirty());
    session.set_state(unsaved_input(&d, &raw, &state), false);
    assert!(!session.query(EndSession::CloseApp));
    assert!(!session.end(EndSession::CloseApp));
    assert!(session.take_refused());
    assert!(!session.may_exit_now());
    // The end of a session is never refused (Windows would end the process anyway).
    assert!(session.query(EndSession::SessionEnd));
}

/// End to end through Win32: the hidden top-level window of `session_end::watch` receives the
/// messages and answers them from the shared state. Only messages to this test process's own
/// window are sent (found by process id and class name). The grace exit is kept from firing by
/// reporting a save in progress.
#[cfg(windows)]
#[test]
fn the_hidden_window_answers_the_restart_manager() {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetWindowThreadProcessId, SendMessageW, WM_ENDSESSION, WM_QUERYENDSESSION,
    };
    use windows::core::BOOL;

    unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> BOOL {
        // SAFETY: `data` is the `&mut Option<HWND>` below, alive during EnumWindows.
        let found = unsafe { &mut *(data.0 as *mut Option<HWND>) };
        let mut pid = 0u32;
        // SAFETY: valid out pointer.
        unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut pid)) };
        if pid != std::process::id() {
            return true.into();
        }
        let mut buf = [0u16; 64];
        // SAFETY: valid buffer.
        let n = usize::try_from(unsafe { GetClassNameW(hwnd, &mut buf) }).unwrap_or(0);
        if String::from_utf16_lossy(&buf[..n]) == "TesseraSettingsSession" {
            *found = Some(hwnd);
            return false.into();
        }
        true.into()
    }

    let session = SessionEnd::new(|| {});
    crate::session_end::watch(&session);
    let mut window = None;
    for _ in 0..200 {
        // SAFETY: the callback only touches `window`.
        let _ = unsafe { EnumWindows(Some(visit), LPARAM(&raw mut window as isize)) };
        if window.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let window = window.expect("the hidden session window exists (top-level, this process)");
    let closeapp = LPARAM(tessera_common::end_session::ENDSESSION_CLOSEAPP as isize);
    // SAFETY: messages to our own window; the procedure only reads the shared state.
    let send = |msg, w: usize, l: LPARAM| unsafe { SendMessageW(window, msg, Some(WPARAM(w)), Some(l)).0 };

    session.set_state(true, false);
    assert_eq!(send(WM_QUERYENDSESSION, 0, closeapp), 0, "unsaved: refused");
    assert!(session.take_refused());
    assert_eq!(send(WM_QUERYENDSESSION, 0, LPARAM(0)), 1, "the end of the session is never refused");

    // Nothing unsaved, but a save "in progress" keeps the 10 s grace exit from ending the test.
    session.set_state(false, true);
    assert_eq!(send(WM_QUERYENDSESSION, 0, closeapp), 1);
    assert!(!session.take_close(), "the question alone does not close");
    let _ = send(WM_ENDSESSION, 0, closeapp);
    assert!(!session.take_close(), "a cancelled end does not close");
    let _ = send(WM_ENDSESSION, 1, closeapp);
    assert!(session.take_close(), "the installer's WM_ENDSESSION closes the window");
}

/// Probe for a real Restart Manager run (`review-tests/phase-7-attempt-3-rm.ps1` starts the test
/// binary with this test only, without a console, then calls `RmShutdown` for a file this
/// process holds open). Writes what the session end state saw into marker files. Ignored in
/// normal runs.
#[cfg(windows)]
#[test]
#[ignore = "driven by review-tests/phase-7-attempt-3-rm.ps1"]
fn rm_probe() {
    let Ok(dir) = std::env::var("REVIEW_RM_DIR") else { return };
    let dir = std::path::PathBuf::from(dir);
    let unsaved = std::env::var("REVIEW_RM_UNSAVED").is_ok_and(|v| v == "1");
    let _held = std::fs::File::create(dir.join("held.bin")).unwrap();
    let session = SessionEnd::new(|| {});
    session.set_state(unsaved, false);
    crate::session_end::watch(&session);
    std::thread::sleep(std::time::Duration::from_millis(300));
    std::fs::write(dir.join("ready"), std::process::id().to_string()).unwrap();
    let start = std::time::Instant::now();
    while start.elapsed() < std::time::Duration::from_secs(60) {
        if session.take_refused() {
            std::fs::write(dir.join("refused"), format!("{:?}", start.elapsed())).unwrap();
        }
        if session.take_close() {
            // A real window would close now; this probe does not, so the 10 s grace exit of
            // `session_end` ends the process (exit code 0) when nothing is unsaved.
            std::fs::write(dir.join("close"), format!("{:?}", start.elapsed())).unwrap();
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    std::fs::write(dir.join("timeout"), "").unwrap();
}

/// The restart line that `register_restart` passes to `RegisterApplicationRestart` is split back
/// into the same arguments by Windows (`CommandLineToArgvW`, which the Rust runtime matches).
#[cfg(windows)]
#[test]
fn the_restart_line_round_trips_through_windows() {
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::UI::Shell::CommandLineToArgvW;
    use windows::core::HSTRING;

    for config in [
        r"C:\Users\Jürgen Müller\my dotfiles\tessera.toml",
        r"C:\dir with space\",
        r#"C:\odd"name\tessera.toml"#,
        r"\\server\share\tessera config\tessera.toml",
        "relative dir/tessera.toml",
    ] {
        let args = restart_arguments(Some(std::path::Path::new(config)));
        let line = format!("tessera-settings.exe {}", restart_command_line(&args));
        let mut count = 0;
        // SAFETY: valid NUL terminated string; the result is freed with LocalFree.
        let parsed = unsafe {
            let argv = CommandLineToArgvW(&HSTRING::from(line.as_str()), &raw mut count);
            assert!(!argv.is_null());
            let n = usize::try_from(count).unwrap();
            let v: Vec<String> = (0..n).map(|i| (*argv.add(i)).to_string().unwrap()).collect();
            let _ = LocalFree(Some(HLOCAL(argv.cast())));
            v
        };
        assert_eq!(&parsed[1..], &args[..], "{line}");
        assert!(line.encode_utf16().count() < 1024, "RESTART_MAX_CMD_LINE");
    }
}
