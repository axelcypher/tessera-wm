//! Program icons for the stackbar tabs: the conversion lives in [`tessera_common::app_icon`]
//! (shared with the bar's taskbar widget); this module adds the class name and the background
//! loader of the daemon.
//!
//! The class icon is in memory and read on the platform thread ([`class_icon`]). Reading the
//! icon of an executable means file I/O (slow on a network drive), so it is done by a
//! background thread ([`IconLoader`]); the tab is drawn without the icon until it arrives.

use crossbeam_channel::Sender;
pub use tessera_common::app_icon::{IconImage, class_icon, executable_icon, is_shared_host};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::GetClassNameW;

/// The class name of window `h` (no message is sent).
pub fn class_name(h: HWND) -> String {
    let mut buf = [0u16; 256];
    // SAFETY: valid buffer; reads window data without sending a message.
    let len = unsafe { GetClassNameW(h, &mut buf) };
    String::from_utf16_lossy(&buf[..usize::try_from(len).unwrap_or(0).min(buf.len())])
}

/// The icon of an executable as loaded by an [`IconLoader`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedIcon {
    /// The executable.
    pub path: String,
    /// The requested size in pixels.
    pub size: i32,
    /// The icon (`None`: the file has none or cannot be read).
    pub image: Option<IconImage>,
}

/// Reads the icons of executables on a background thread and hands each result to a callback
/// (which wakes the platform thread). The thread starts with the first request and ends when the
/// loader is dropped.
pub struct IconLoader {
    deliver: Option<Box<dyn Fn(LoadedIcon) + Send>>,
    tx: Option<Sender<(String, i32)>>,
}

impl std::fmt::Debug for IconLoader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IconLoader").field("running", &self.tx.is_some()).finish_non_exhaustive()
    }
}

impl IconLoader {
    /// A loader that reports every icon to `deliver` (called on the background thread).
    pub fn new(deliver: impl Fn(LoadedIcon) + Send + 'static) -> Self {
        Self { deliver: Some(Box::new(deliver)), tx: None }
    }

    /// Asks for the icon of `path` at `size` pixels. Returns `false` if it cannot be loaded (the
    /// thread could not be started).
    pub fn request(&mut self, path: &str, size: i32) -> bool {
        if self.tx.is_none() {
            let Some(deliver) = self.deliver.take() else { return false };
            let (tx, rx) = crossbeam_channel::unbounded::<(String, i32)>();
            let spawned = std::thread::Builder::new().name("stackbar-icons".into()).spawn(move || {
                for (path, size) in rx {
                    let image = executable_icon(&path, size);
                    deliver(LoadedIcon { path, size, image });
                }
            });
            if let Err(e) = spawned {
                tracing::warn!("cannot start the thread that loads program icons: {e}");
                return false;
            }
            self.tx = Some(tx);
        }
        self.tx.as_ref().is_some_and(|tx| tx.send((path.to_owned(), size)).is_ok())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn system_exe(name: &str) -> String {
        let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_owned());
        format!(r"{root}\{name}")
    }

    #[test]
    fn the_loader_reads_icons_in_the_background() {
        let _gdi = crate::win::gdi_test_lock();
        let (tx, rx) = crossbeam_channel::unbounded();
        let mut loader = IconLoader::new(move |icon| {
            let _ = tx.send((icon, std::thread::current().name().map(str::to_owned)));
        });
        let path = system_exe(r"System32\notepad.exe");
        assert!(loader.request(&path, 16));
        assert!(loader.request(r"C:\does\not\exist.exe", 16));
        let (first, thread) = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        assert_eq!((first.path.as_str(), first.size), (path.as_str(), 16));
        assert!(first.image.is_some());
        assert_eq!(thread.as_deref(), Some("stackbar-icons"), "not on the calling thread");
        let (second, _) = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        assert_eq!(second.image, None);
    }
}
