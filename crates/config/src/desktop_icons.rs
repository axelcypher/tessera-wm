//! The `[desktop_icons]` section: opacity, hiding and auto-hiding of the desktop icons, and the
//! status the daemon reports for them (`tesserac desktop-icons`).
//!
//! Tessera changes only the icon view of the desktop (Explorer's `SysListView32`), from its own
//! process: it makes the view translucent (a layered window) or hides it. The shell's own "Show
//! desktop icons" setting is never changed. See `docs/daemon.md`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Lowest accepted [`DesktopIconsConfig::opacity`] (lower values would leave icons that cannot
/// be seen but can still be clicked; `hidden = true` hides them).
pub const MIN_OPACITY: u8 = 10;
/// Accepted range of [`DesktopIconsConfig::auto_hide_delay`] in seconds.
pub const AUTO_HIDE_DELAY_RANGE: (f64, f64) = (1.0, 3600.0);
/// Accepted range of [`DesktopIconsConfig::fade`] in seconds.
pub const FADE_RANGE: (f64, f64) = (0.0, 2.0);

/// The `[desktop_icons]` section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct DesktopIconsConfig {
    /// Opacity of the desktop icons in percent (10–100; 100 leaves them as Windows draws them).
    /// To make them invisible, hide them (`hidden`, `hide-desktop-icons`).
    #[schemars(range(min = 10, max = 100))]
    pub opacity: u8,
    /// Hide the desktop icons while Tessera runs (`toggle-desktop-icons` shows them again).
    /// The shell's "Show desktop icons" setting stays as it is.
    pub hidden: bool,
    /// Fade the icons out after `auto_hide_delay` seconds without mouse activity over the
    /// desktop; they fade in again when the mouse moves onto the desktop, the desktop is clicked
    /// or shown (Win+D), or has the keyboard focus.
    pub auto_hide: bool,
    /// Seconds without activity over the desktop before the icons fade out (1–3600).
    #[schemars(range(min = 1, max = 3600))]
    pub auto_hide_delay: f64,
    /// Duration of the fades in seconds (0–2; 0 switches at once).
    #[schemars(range(min = 0, max = 2))]
    pub fade: f64,
}

impl Default for DesktopIconsConfig {
    fn default() -> Self {
        Self { opacity: 100, hidden: false, auto_hide: false, auto_hide_delay: 5.0, fade: 0.2 }
    }
}

impl DesktopIconsConfig {
    /// The opacity as a window alpha value (26–255), clamped to the accepted range.
    #[must_use]
    pub fn alpha(&self) -> u8 {
        let percent = u32::from(self.opacity.clamp(MIN_OPACITY, 100));
        u8::try_from((percent * 255 + 50) / 100).unwrap_or(u8::MAX)
    }

    /// The auto-hide delay in milliseconds, clamped to the accepted range.
    #[must_use]
    pub fn auto_hide_delay_ms(&self) -> u64 {
        seconds_to_ms(self.auto_hide_delay, AUTO_HIDE_DELAY_RANGE)
    }

    /// The fade duration in milliseconds, clamped to the accepted range.
    #[must_use]
    pub fn fade_ms(&self) -> u64 {
        seconds_to_ms(self.fade, FADE_RANGE)
    }

    /// Whether Tessera changes the icons at all with these settings (otherwise it leaves them
    /// alone until a command hides them).
    #[must_use]
    pub fn changes_icons(&self) -> bool {
        self.opacity < 100 || self.hidden || self.auto_hide
    }
}

fn seconds_to_ms(seconds: f64, (min, max): (f64, f64)) -> u64 {
    let s = if seconds.is_finite() { seconds.clamp(min, max) } else { min };
    // At most 3600 s: the product fits easily.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let ms = (s * 1000.0).round() as u64;
    ms
}

/// What the daemon does with the desktop icons (`tesserac desktop-icons`, the `desktop-icons`
/// IPC request).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct DesktopIconsStatus {
    /// The configured opacity in percent.
    pub opacity: u8,
    /// Hidden by a command or `hidden = true`.
    pub hidden: bool,
    /// Auto-hide is enabled.
    pub auto_hide: bool,
    /// The auto-hide delay in milliseconds.
    pub auto_hide_delay_ms: u64,
    /// Faded out by auto-hide right now.
    pub auto_hidden: bool,
    /// Window management is paused (the icons are shown as Windows draws them).
    pub paused: bool,
    /// What Tessera asks for now: the icons are shown.
    pub visible: bool,
    /// What Tessera asks for now: the opacity as an alpha value (0–255).
    pub alpha: u8,
    /// The opacity of the icons can be changed on this system. `false` after a failure: the
    /// icons are only shown and hidden then, without fades.
    pub opacity_supported: bool,
    /// The last problem: why the opacity cannot be changed, or that the icon view was not found.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    /// `desktop_icons.hidden` is locked by the machine policy (the commands are refused).
    pub locked: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_converted_and_clamped() {
        let mut c = DesktopIconsConfig::default();
        assert_eq!(c.alpha(), 255);
        assert!(!c.changes_icons());
        c.opacity = 40;
        assert_eq!(c.alpha(), 102);
        assert!(c.changes_icons());
        c.opacity = 0;
        assert_eq!(c.alpha(), 26, "never below 10 %");
        c.opacity = 200;
        assert_eq!(c.alpha(), 255);
        assert_eq!(c.auto_hide_delay_ms(), 5000);
        assert_eq!(c.fade_ms(), 200);
        c.fade = f64::NAN;
        c.auto_hide_delay = 1e9;
        assert_eq!(c.fade_ms(), 0);
        assert_eq!(c.auto_hide_delay_ms(), 3_600_000);
    }
}
