//! Reviewer tests, phase 7 attempt 3: the settings application and installers (Restart
//! Manager, V2-M1).
//!
//! Run: include temporarily as a child module of `crates/settings/src/ui/hotkeys_page.rs`
//!
//! ```ignore
//! #[cfg(test)]
//! #[path = "../../../../review-tests/phase-7-attempt-3-settings.rs"]
//! mod review_p7a3;
//! ```
//!
//! and run `cargo test -p tessera-settings review_p7a3` (none of these tests opens a window,
//! talks to Tessera or writes outside the temp directory).
//!
//! Expected on the reviewed commit (`c04396e`):
//! * `installer_drops_a_key_combination_being_typed_bug`: FAILS (finding P7v3-N1). The state the
//!   window reports to the end session thread (`doc.is_dirty() || raw.has_unapplied()`,
//!   `ui/mod.rs:1281`) does not include a key combination typed into a field that still has the
//!   focus; the regular close path stores it first (`commit_typed_keys`, `ui/mod.rs:691`) and
//!   asks. `installer_requests` sets `allow_close` (`ui/mod.rs:681`), so `close_requests` and
//!   with it `commit_typed_keys` never run: the typed combination is gone.
//! * `close_is_not_rechecked_on_the_ui_thread_bug`: FAILS (finding P7v3-N1, second part). A
//!   change made in the frame during which the installer's messages arrive is reported only at
//!   the end of that frame; the close flag set before is still honoured in the next frame.
//! * the others: PASS, among them `the_hidden_window_answers_the_restart_manager` (Win32 end to
//!   end through the hidden window of `session_end::watch`).
//! * `rm_probe` (ignored) is driven by `phase-7-attempt-3-rm.ps1`: a real `RmShutdown` against
//!   the hidden window. Result on the reviewed commit: nothing unsaved → `RmShutdown` 0 after
//!   10.1 s (close flag after 0.4 s, grace exit after 10 s); unsaved → `ERROR_FAIL_SHUTDOWN`
//!   (351) after 0.2 s, process keeps running; unsaved with `RmForceShutdown` → 0 after 30.1 s,
//!   the process is terminated.

use std::sync::Arc;

use super::*;
use crate::backend::config::{Layers, schema_json};
use crate::document::Document;
use crate::raw_text::RawText;
use crate::schema::Schema;
use crate::session_end::{SessionEnd, restart_arguments};
use crate::storage::{DiskState, Fingerprint};
use crate::ui::widgets::{Live, UiState};
use tessera_common::end_session::{EndSession, restart_command_line};

fn doc(text: &str) -> Document {
    let disk =
        DiskState { path: "tessera.toml".into(), text: text.to_owned(), bom: false, fingerprint: Fingerprint::of(text.as_bytes()) };
    Document::open(disk, Arc::new(Schema::new(schema_json())), Arc::new(Layers::builtin_only()))
}

/// What `App::update` reports after every frame (`ui/mod.rs:1281`).
fn reported_unsaved(d: &Document, raw: &RawText) -> bool {
    d.is_dirty() || raw.has_unapplied()
}

#[test]
fn installer_drops_a_key_combination_being_typed_bug() {
    let file = "[hotkeys.bindings]\n\"alt+h\" = \"focus left\"\n";
    let mut d = doc(file);
    let raw = RawText::default();
    let live = Live::default();
    let mut state = UiState::default();
    let bindings = KeyPath::parse("hotkeys.bindings");
    // The user is typing a new combination for alt+h; the field still has the focus.
    let key = KeyPath::parse("key-h");
    state.buffers.insert(key.clone(), "alt+j".to_owned());
    state.typed_keys.insert(key, (CaptureTarget::BindingKey(bindings, "alt+h".into()), "alt+h".to_owned()));

    // The installer asks: the end session thread only knows the reported state.
    let session = SessionEnd::new(|| {});
    session.set_state(reported_unsaved(&d, &raw), false);
    let agreed = session.query(EndSession::CloseApp);
    let closes = session.end(EndSession::CloseApp);

    // What the regular close (the window's X) does first: store the typed combination.
    let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
    let invalid = commit_typed_keys(&mut ctx);
    let regular_close_asks = invalid || d.is_dirty();
    assert!(regular_close_asks, "precondition: closing the window would ask about it");

    assert!(
        !(agreed && closes),
        "an installer closes the window without asking although the regular close would ask: the typed \
         key combination is lost"
    );
}

#[test]
fn close_is_not_rechecked_on_the_ui_thread_bug() {
    let session = SessionEnd::new(|| {});
    // End of frame N-1: nothing unsaved.
    session.set_state(false, false);
    // During frame N the user changes a value; meanwhile the installer's messages arrive on the
    // end session thread and see the state of frame N-1.
    assert!(session.query(EndSession::CloseApp));
    assert!(session.end(EndSession::CloseApp));
    // End of frame N: the change is reported.
    session.set_state(true, false);
    // Frame N+1, `installer_requests` (before anything else): it closes when `take_close` says
    // so, with `allow_close = true` and without looking at the document again.
    assert!(!session.may_exit_now(), "the grace exit is safe: it re-reads the state");
    assert!(!session.take_close(), "the close must not happen with unsaved changes reported by now");
}

#[test]
fn unsaved_document_refuses_and_saving_blocks_the_grace_exit() {
    let mut d = doc("[general]\n");
    let raw = RawText::default();
    let session = SessionEnd::new(|| {});
    session.set_state(reported_unsaved(&d, &raw), false);
    assert!(session.query(EndSession::CloseApp), "nothing unsaved yet");
    assert!(d.set(&KeyPath::parse("general.focus_follows_mouse"), Value::Boolean(true)).is_ok());
    assert!(d.is_dirty());
    session.set_state(reported_unsaved(&d, &raw), false);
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
#[ignore = "driven by phase-7-attempt-3-rm.ps1"]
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
