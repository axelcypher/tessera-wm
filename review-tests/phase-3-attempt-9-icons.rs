// Review phase 3, attempt 9: program icons of the stackbar tabs (`win/app_icon.rs`).
//
// Reads icons from executables of Windows itself; no window is created and no message is sent.
//
// Use: add
//     #[cfg(test)]
//     #[path = "../../../../review-tests/phase-3-attempt-9-icons.rs"]
//     mod review_p3v9_icons;
// at the end of `crates/daemon/src/win/app_icon.rs`, then
//     cargo +1.97.0 test -p tessera-daemon --release --lib review_p3v9_icons -- --test-threads=1 --nocapture

#![allow(clippy::unwrap_used, clippy::expect_used)]

use windows::Win32::System::Threading::{GR_GDIOBJECTS, GR_USEROBJECTS, GetCurrentProcess, GetGuiResources};

use super::*;

fn gui_objects() -> (u32, u32) {
    // SAFETY: pseudo handle of the own process.
    unsafe {
        let p = GetCurrentProcess();
        (GetGuiResources(p, GR_GDIOBJECTS), GetGuiResources(p, GR_USEROBJECTS))
    }
}

fn system_exe(name: &str) -> String {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_owned());
    format!(r"{root}\{name}")
}

#[test]
fn review_p3v9_icons_executable_icons_do_not_leak() {
    let paths = [system_exe("explorer.exe"), system_exe(r"System32\notepad.exe"), system_exe(r"System32\cmd.exe")];
    for p in &paths {
        assert!(executable_icon(p, 16).is_some(), "{p}");
    }
    let before = gui_objects();
    let start = std::time::Instant::now();
    let runs = 300u32;
    for i in 0..runs {
        let path = &paths[(i % 3) as usize];
        let size = [16, 20, 24, 32][(i % 4) as usize];
        let image = executable_icon(path, size).unwrap();
        assert_eq!(image.pixels.len(), (size * size * 4) as usize);
    }
    let per_icon = start.elapsed() / runs;
    let after = gui_objects();
    println!("GDI/USER objects before {before:?}, after {runs} icons {after:?}; {per_icon:?} per icon");
    assert_eq!(before, after, "the extracted icons and the DIBs of the conversion are released");
}

#[test]
fn review_p3v9_icons_missing_files_give_none() {
    assert_eq!(executable_icon(r"C:\does\not\exist\nothing.exe", 16), None);
    assert_eq!(executable_icon("", 16), None);
}
