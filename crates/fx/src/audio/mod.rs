//! System audio for audio reactive packages: the platform independent analysis (FFT, bands,
//! smoothing, sample conversion) and the snapshot shared with the render thread. The WASAPI
//! loopback capture lives in the Windows layer.

pub mod analysis;
pub mod fft;
pub mod format;
pub mod onset;

use std::sync::{Arc, Mutex, PoisonError};

use serde::Serialize;

pub use analysis::{Analyzer, AudioFrame};

/// The latest analysis, written by the capture thread and read by the render thread once per
/// frame. A mutex is fine: both sides hold it for a copy of 29 numbers.
#[derive(Debug, Clone, Default)]
pub struct SharedAudio(Arc<Mutex<AudioFrame>>);

impl SharedAudio {
    /// The latest frame.
    #[must_use]
    pub fn get(&self) -> AudioFrame {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Publishes a frame.
    pub fn set(&self, frame: AudioFrame) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = frame;
    }
}

/// The output device that `[wallpaper] audio_device` (`wanted`) chooses among the active ones,
/// given as `(endpoint id, friendly name)`: its index, or `None` for an empty setting (the
/// default device) and when none matches. The setting is trimmed and case is ignored. A full
/// endpoint id or a full name wins over a part of a name (`"Speakers"` picks "Speakers" over
/// "Speakers (USB Audio)"); otherwise the first device whose name contains the setting.
#[must_use]
pub fn pick_device(wanted: &str, endpoints: &[(String, String)]) -> Option<usize> {
    let wanted = wanted.trim().to_lowercase();
    if wanted.is_empty() {
        return None;
    }
    let lower = |s: &str| s.trim().to_lowercase();
    endpoints
        .iter()
        .position(|(id, _)| lower(id) == wanted)
        .or_else(|| endpoints.iter().position(|(_, name)| lower(name) == wanted))
        .or_else(|| endpoints.iter().position(|(_, name)| lower(name).contains(&wanted)))
}

/// Whether the periodic device check should restart the capture, which captures the device with
/// the id `current` (`fallback`: the default device, because `wanted` matched none). `listed`
/// are the active output devices as `(endpoint id, friendly name)`, `None` when they could not
/// be listed; `default` is the id of the default device, `None` when it could not be read.
///
/// With an empty `wanted` the capture follows the default device. Otherwise the selected device
/// stays as long as its id is active (a name that cannot be read for a moment, a renamed device
/// or another device that also contains the text change nothing); when it is gone, the capture
/// switches to the device that `wanted` matches then, or the default one. In a fallback it
/// switches to the device as soon as one matches, and follows the default device meanwhile. A
/// failed listing or an unreadable default device change nothing.
#[must_use]
pub fn device_changed(
    wanted: &str,
    current: &str,
    fallback: bool,
    listed: Option<&[(String, String)]>,
    default: Option<&str>,
) -> bool {
    let default_moved = default.is_some_and(|d| d != current);
    if wanted.trim().is_empty() {
        return default_moved;
    }
    let Some(listed) = listed else { return false };
    if !fallback && listed.iter().any(|(id, _)| id == current) {
        return false;
    }
    match pick_device(wanted, listed) {
        Some(i) => listed[i].0 != current,
        None if fallback => default_moved,
        None => true,
    }
}

/// The warning when the output devices cannot be listed (`error`) to look for `[wallpaper]
/// audio_device`, so the default device (`device`) is captured for now; the check every two
/// seconds looks again.
#[must_use]
pub fn listing_warning(error: &str, device: &str) -> String {
    format!(
        "cannot list the output devices to find audio_device ({error}); capturing the default device ({device})          for now and trying again"
    )
}

/// The warning when `[wallpaper] audio_device` (`wanted`) matches no active output device and
/// the default one (`device`) is captured instead.
#[must_use]
pub fn fallback_warning(wanted: &str, device: &str) -> String {
    format!(
        "no active output device matches audio_device = \"{}\"; capturing the default device ({device})",
        wanted.trim()
    )
}

/// State of the capture, reported in `tesserac fx status`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
#[serde(tag = "state", rename_all = "kebab-case")]
pub enum AudioStatus {
    /// Not needed (no audio reactive package visible, or `wallpaper.audio = false`).
    #[default]
    Stopped,
    /// Capturing from the named endpoint.
    Running {
        /// Friendly name or id of the render endpoint.
        device: String,
        /// Mix format sample rate.
        sample_rate: u32,
        /// Why another device than the one asked for is captured (`[wallpaper] audio_device`
        /// matches no active output device, so the default one is used).
        #[serde(skip_serializing_if = "Option::is_none")]
        warning: Option<String>,
        /// The friendly names of the active output devices (for `[wallpaper] audio_device`).
        #[serde(skip_serializing_if = "Vec::is_empty")]
        devices: Vec<String>,
    },
    /// Capture failed; retried with backoff.
    Error {
        /// What went wrong.
        message: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    fn endpoints() -> Vec<(String, String)> {
        [
            ("{0.0.0.00000000}.{aaaa}", "Speakers (USB Audio)"),
            ("{0.0.0.00000000}.{bbbb}", "Speakers"),
            ("{0.0.0.00000000}.{cccc}", "HyperX QuadCast S"),
            ("{0.0.0.00000000}.{dddd}", "LG ULTRAGEAR (NVIDIA High Definition Audio)"),
        ]
        .iter()
        .map(|(id, name)| ((*id).to_owned(), (*name).to_owned()))
        .collect()
    }

    /// `[wallpaper] audio_device`: empty is the default device; an id or a full name first,
    /// then a part of a name, case ignored and trimmed; nothing when no device matches.
    #[test]
    fn audio_devices_are_picked_by_name_or_id() {
        let list = endpoints();
        assert_eq!(pick_device("", &list), None, "the default device");
        assert_eq!(pick_device("   ", &list), None);
        assert_eq!(pick_device("speakers", &list), Some(1), "the full name wins over a part");
        assert_eq!(pick_device("usb", &list), Some(0));
        assert_eq!(pick_device("  quadcast ", &list), Some(2));
        assert_eq!(pick_device("nvidia", &list), Some(3));
        assert_eq!(pick_device("{0.0.0.00000000}.{CCCC}", &list), Some(2), "the endpoint id");
        assert_eq!(pick_device("Kopfhörer", &list), None, "no match: the caller falls back");
        assert_eq!(pick_device("speakers", &[]), None);
        let warning = fallback_warning(" Kopfhörer ", "Speakers");
        assert_eq!(
            warning,
            "no active output device matches audio_device = \"Kopfhörer\"; capturing the default device (Speakers)"
        );
    }

    /// The warning of a fallback and the active devices are part of the status; without them
    /// the status is unchanged.
    #[test]
    fn the_status_names_a_fallback_and_the_devices() {
        let running = |warning: Option<String>, devices: &[&str]| AudioStatus::Running {
            device: "Speakers".into(),
            sample_rate: 48_000,
            warning,
            devices: devices.iter().map(|d| (*d).to_owned()).collect(),
        };
        let plain = serde_json::to_value(running(None, &[])).unwrap();
        assert_eq!(plain, serde_json::json!({ "state": "running", "device": "Speakers", "sample_rate": 48_000 }));
        let fallback = serde_json::to_value(running(Some("no match".into()), &["Speakers", "Headset"])).unwrap();
        assert_eq!(fallback["warning"], "no match");
        assert_eq!(fallback["devices"], serde_json::json!(["Speakers", "Headset"]));
    }

    /// The periodic check follows the default device without a setting; with one it switches
    /// to the device that matches, back to the default one only when the selected device is
    /// gone, and never because the devices could not be listed or a name not read.
    #[test]
    fn the_device_check_switches_only_for_real_changes() {
        let list = endpoints();
        let (usb, plain, quadcast) = ("{0.0.0.00000000}.{aaaa}", "{0.0.0.00000000}.{bbbb}", "{0.0.0.00000000}.{cccc}");
        // No setting: the default device.
        assert!(!device_changed("", plain, false, None, Some(plain)));
        assert!(device_changed(" ", plain, false, None, Some(usb)));
        assert!(!device_changed("", plain, false, None, None), "default device unreadable: keep");
        // The selected device is captured: nothing changes, not even if the default does.
        assert!(!device_changed("quadcast", quadcast, false, Some(&list), Some(usb)));
        // The listing failed: keep the device, also in a fallback.
        assert!(!device_changed("quadcast", quadcast, false, None, Some(usb)));
        assert!(!device_changed("quadcast", usb, true, None, Some(plain)));
        // Its name cannot be read for a moment (or it was renamed): it is still active, keep it.
        let unnamed: Vec<(String, String)> = list
            .iter()
            .map(|(id, name)| (id.clone(), if id == quadcast { String::new() } else { name.clone() }))
            .collect();
        assert!(!device_changed("quadcast", quadcast, false, Some(&unnamed), Some(usb)));
        // It is gone: to the default device.
        let gone: Vec<(String, String)> = list.iter().filter(|(id, _)| id != quadcast).cloned().collect();
        assert!(device_changed("quadcast", quadcast, false, Some(&gone), Some(usb)));
        // In a fallback: back to the device once it is there, follow the default meanwhile.
        assert!(device_changed("quadcast", usb, true, Some(&list), Some(usb)));
        assert!(!device_changed("quadcast", usb, true, Some(&gone), Some(usb)));
        assert!(device_changed("quadcast", usb, true, Some(&gone), Some(plain)));
        // Another device also contains the text (or matches it better): the captured one stays
        // while it is active (P9v8-N4).
        assert!(!device_changed("speakers", usb, false, Some(&list), Some(usb)));
        let plain_unnamed: Vec<(String, String)> = list
            .iter()
            .map(|(id, name)| (id.clone(), if id == plain { String::new() } else { name.clone() }))
            .collect();
        assert!(!device_changed("speakers", plain, false, Some(&plain_unnamed), Some(usb)), "name unreadable");
        // Gone: to the device that matches then.
        let usb_gone: Vec<(String, String)> = list.iter().filter(|(id, _)| id != usb).cloned().collect();
        assert!(device_changed("speakers", usb, false, Some(&usb_gone), Some(quadcast)));
        assert!(listing_warning("E_FAIL", "Speakers").contains("cannot list the output devices"));
    }
}
