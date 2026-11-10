//! The icons of the apps on the *App rules* page: the icon of a running executable, read on a
//! background thread (the file may be on a slow drive) once per executable and kept as a texture.
//! Apps that do not run get a letter tile instead (drawn by the page).

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

use eframe::egui;
use tessera_common::app_icon::IconImage;

/// The size the icons are read at (they are drawn at 22 px; twice that for high DPI).
const ICON_SIZE: i32 = 48;

enum Slot {
    Pending,
    Missing,
    Ready(egui::TextureHandle),
}

type Batch = Vec<(String, Option<IconImage>)>;

/// The icons read so far, by lower-case executable name.
#[derive(Default)]
pub(crate) struct AppIcons {
    icons: HashMap<String, Slot>,
    loading: Option<Receiver<Batch>>,
}

impl std::fmt::Debug for AppIcons {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let ready = self.icons.values().filter(|s| matches!(s, Slot::Ready(_))).count();
        f.debug_struct("AppIcons").field("known", &self.icons.len()).field("ready", &ready).finish()
    }
}

impl AppIcons {
    /// The texture of the executable `exe`, if it was read.
    pub(crate) fn get(&self, exe: &str) -> Option<&egui::TextureHandle> {
        match self.icons.get(&exe.to_lowercase()) {
            Some(Slot::Ready(t)) => Some(t),
            _ => None,
        }
    }

    /// Takes the icons the background thread has read, and starts reading the icons of the
    /// running executables `running` that are not known yet (one batch at a time).
    pub(crate) fn update(&mut self, ctx: &egui::Context, running: &[String]) {
        if let Some(rx) = &self.loading {
            match rx.try_recv() {
                Ok(batch) => {
                    for (name, icon) in batch {
                        let slot = icon.map_or(Slot::Missing, |i| Slot::Ready(texture(ctx, &name, &i)));
                        self.icons.insert(name, slot);
                    }
                    self.loading = None;
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(100));
                    return;
                }
                Err(TryRecvError::Disconnected) => {
                    self.loading = None;
                    for slot in self.icons.values_mut() {
                        if matches!(slot, Slot::Pending) {
                            *slot = Slot::Missing;
                        }
                    }
                }
            }
        }
        let mut wanted: Vec<String> =
            running.iter().map(|n| n.to_lowercase()).filter(|n| !n.is_empty() && !self.icons.contains_key(n)).collect();
        wanted.sort_unstable();
        wanted.dedup();
        if wanted.is_empty() {
            return;
        }
        for n in &wanted {
            self.icons.insert(n.clone(), Slot::Pending);
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let names = wanted.clone();
        let spawned = std::thread::Builder::new().name("app-icons".into()).spawn(move || {
            let _ = tx.send(crate::platform::running_app_icons(&names, ICON_SIZE));
        });
        match spawned {
            Ok(_) => {
                self.loading = Some(rx);
                ctx.request_repaint_after(Duration::from_millis(100));
            }
            Err(e) => {
                tracing::warn!("cannot read the application icons: {e}");
                for n in wanted {
                    self.icons.insert(n, Slot::Missing);
                }
            }
        }
    }
}

/// A texture of premultiplied BGRA pixels.
fn texture(ctx: &egui::Context, name: &str, icon: &IconImage) -> egui::TextureHandle {
    let rgba: Vec<u8> = icon.pixels.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
    let size = usize::try_from(icon.size).unwrap_or(0);
    let image = if rgba.len() == size * size * 4 {
        egui::ColorImage::from_rgba_premultiplied([size, size], &rgba)
    } else {
        egui::ColorImage::new([1, 1], vec![egui::Color32::TRANSPARENT])
    };
    ctx.load_texture(format!("app-icon-{name}"), image, egui::TextureOptions::LINEAR)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn icons_become_textures() {
        let ctx = egui::Context::default();
        let mut icons = AppIcons::default();
        let (tx, rx) = std::sync::mpsc::channel();
        icons.loading = Some(rx);
        icons.icons.insert("a.exe".into(), Slot::Pending);
        let pixel = IconImage { size: 1, pixels: vec![10, 20, 30, 255] };
        tx.send(vec![("a.exe".into(), Some(pixel)), ("b.exe".into(), None)]).unwrap();
        icons.update(&ctx, &[]);
        assert!(icons.get("A.EXE").is_some(), "ignoring case");
        assert!(icons.get("b.exe").is_none());
        assert!(icons.loading.is_none());
        // Nothing to read: no thread.
        icons.update(&ctx, &["a.exe".into(), "B.exe".into()]);
        assert!(icons.loading.is_none());
    }
}
