//! The `[wallpaper]` and `[rgb]` sections: animated wallpapers and RGB device control.

use std::collections::BTreeMap;
use std::path::PathBuf;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tessera_core::Color;

/// A wallpaper or effect parameter value.
///
/// Deserialization is implemented by hand so that an unsupported value gets a precise message.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(untagged)]
pub enum ParamValue {
    /// A boolean (`true` = 1.0).
    Bool(bool),
    /// A number.
    Number(f64),
    /// Colours are written as hex strings (`"#ff8800"`).
    Text(String),
    /// Up to four numbers (vectors).
    List(Vec<f64>),
}

impl<'de> Deserialize<'de> for ParamValue {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;

        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = ParamValue;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a boolean, a number, a string (e.g. a colour \"#ff8800\") or a list of up to four numbers")
            }

            fn visit_bool<E: serde::de::Error>(self, v: bool) -> Result<ParamValue, E> {
                Ok(ParamValue::Bool(v))
            }

            fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<ParamValue, E> {
                Ok(ParamValue::Number(v as f64))
            }

            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<ParamValue, E> {
                Ok(ParamValue::Number(v as f64))
            }

            fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<ParamValue, E> {
                Ok(ParamValue::Number(v))
            }

            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<ParamValue, E> {
                Ok(ParamValue::Text(v.to_owned()))
            }

            fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<ParamValue, A::Error> {
                let mut list = Vec::new();
                while let Some(x) = seq.next_element::<f64>()? {
                    list.push(x);
                }
                Ok(ParamValue::List(list))
            }
        }

        deserializer.deserialize_any(Visitor)
    }
}

impl ParamValue {
    /// The value as four floats (colours are converted to normalized RGBA).
    #[must_use]
    pub fn to_vec4(&self) -> [f32; 4] {
        match self {
            Self::Bool(b) => [if *b { 1.0 } else { 0.0 }, 0.0, 0.0, 0.0],
            Self::Number(n) => [*n as f32, 0.0, 0.0, 0.0],
            Self::Text(s) => s.parse::<Color>().map(Color::to_f32).unwrap_or([0.0; 4]),
            Self::List(v) => {
                let mut out = [0.0; 4];
                for (o, x) in out.iter_mut().zip(v) {
                    *o = *x as f32;
                }
                out
            }
        }
    }
}

/// Wallpaper assignment for one monitor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WallpaperMonitor {
    /// Monitor index (same order as the window manager).
    pub monitor: usize,
    /// Name of the wallpaper package.
    pub wallpaper: String,
    /// Parameter overrides.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, ParamValue>,
}

/// The `[wallpaper]` section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
#[allow(clippy::struct_excessive_bools)]
pub struct WallpaperConfig {
    /// Show animated wallpapers.
    pub enabled: bool,
    /// Frames per second (lower = less GPU usage).
    pub fps: u32,
    /// Internal render resolution relative to the monitor (0.1–1.0).
    pub render_scale: f32,
    /// Render one wallpaper spanning all monitors instead of one per monitor.
    pub span: bool,
    /// Wallpaper used for monitors without an explicit assignment.
    pub default: String,
    /// Explicit wallpaper assignments per monitor.
    pub monitors: Vec<WallpaperMonitor>,
    /// Parameter overrides per wallpaper name.
    pub params: BTreeMap<String, BTreeMap<String, ParamValue>>,
    /// Additional directories searched for wallpaper packages.
    pub directories: Vec<PathBuf>,
    /// Pause while a fullscreen application is in the foreground.
    pub pause_on_fullscreen: bool,
    /// Pause while running on battery power.
    pub pause_on_battery: bool,
    /// Pause monitors whose wallpaper is completely covered by windows.
    pub pause_when_covered: bool,
    /// Pause while the session is locked.
    pub pause_on_lock: bool,
    /// Capture system audio for audio reactive wallpapers.
    pub audio: bool,
}

impl Default for WallpaperConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            fps: 30,
            render_scale: 1.0,
            span: false,
            default: "aurora".into(),
            monitors: Vec::new(),
            params: BTreeMap::new(),
            directories: Vec::new(),
            pause_on_fullscreen: true,
            pause_on_battery: true,
            pause_when_covered: true,
            pause_on_lock: true,
            audio: true,
        }
    }
}

/// Where RGB colours come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum RgbSource {
    /// Render the configured effect.
    #[default]
    Effect,
    /// Sample the live wallpaper (SignalRGB-wallpaper style sync).
    Wallpaper,
    /// Turn all LEDs off.
    Off,
}

/// RGB device backends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum RgbBackend {
    /// A device exposed by an OpenRGB SDK server (covers hundreds of devices).
    Openrgb,
    /// A WLED controller (UDP realtime protocol).
    Wled,
    /// Razer Chroma via the local Chroma SDK REST service.
    Razer,
}

/// Razer Chroma device categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum RazerDevice {
    /// Keyboards.
    Keyboard,
    /// Mice.
    Mouse,
    /// Mouse pads.
    Mousepad,
    /// Headsets.
    Headset,
    /// Keypads.
    Keypad,
    /// Chroma Link devices.
    Chromalink,
}

/// How the LEDs of a device are laid out inside its canvas rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum LedLayout {
    /// Use the device's own geometry (matrix zones) or a horizontal line.
    #[default]
    Auto,
    /// LEDs in a horizontal line.
    Horizontal,
    /// LEDs in a vertical line.
    Vertical,
    /// Around the edge of the rectangle (e.g. a monitor backlight), clockwise from top-left.
    Ring,
}

/// One RGB device placed on the effect canvas.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RgbDevice {
    /// Display name. For OpenRGB devices this is matched (substring, case-insensitive)
    /// against the controller name unless `match` is set.
    pub name: String,
    /// How the device is driven.
    pub backend: RgbBackend,
    /// Drive this device.
    #[serde(default = "yes")]
    pub enabled: bool,
    /// Host of a WLED controller or OpenRGB server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    /// Port of a WLED controller or OpenRGB server (default: the backend's standard port).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    /// OpenRGB: controller name to match (defaults to `name`).
    #[serde(default, rename = "match", skip_serializing_if = "Option::is_none")]
    pub matcher: Option<String>,
    /// OpenRGB: restrict to one zone of the controller.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone: Option<String>,
    /// WLED: number of LEDs (queried from the controller when omitted).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub led_count: Option<u32>,
    /// Razer: device category.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub razer_device: Option<RazerDevice>,
    /// Position and size on the canvas (0.0–1.0, the canvas covers the wallpaper).
    #[serde(default)]
    pub x: f32,
    /// Vertical position on the canvas (0.0–1.0).
    #[serde(default)]
    pub y: f32,
    /// Width on the canvas (0.0–1.0).
    #[serde(default = "one")]
    pub width: f32,
    /// Height on the canvas (0.0–1.0).
    #[serde(default = "tenth")]
    pub height: f32,
    /// How the LEDs are laid out within the rectangle.
    #[serde(default)]
    pub layout: LedLayout,
    /// Reverse the LED order.
    #[serde(default)]
    pub reverse: bool,
    /// Per-device brightness multiplier.
    #[serde(default = "one")]
    pub brightness: f32,
    /// Gamma correction exponent.
    #[serde(default = "gamma")]
    pub gamma: f32,
    /// White point calibration: the colour the device shows for pure white is scaled by this.
    #[serde(default = "white")]
    pub white_point: Color,
}

const fn yes() -> bool {
    true
}
const fn one() -> f32 {
    1.0
}
const fn tenth() -> f32 {
    0.1
}
const fn gamma() -> f32 {
    1.0
}
const fn white() -> Color {
    Color::WHITE
}

/// Connection to an OpenRGB SDK server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct OpenRgbServer {
    /// Connect to the OpenRGB server.
    pub enabled: bool,
    /// Host name or address of the server.
    pub host: String,
    /// TCP port of the server.
    pub port: u16,
    /// Add every controller of the server automatically (stacked on the canvas).
    pub auto_add: bool,
}

impl Default for OpenRgbServer {
    fn default() -> Self {
        Self { enabled: true, host: "127.0.0.1".into(), port: 6742, auto_add: true }
    }
}

/// The `[rgb]` section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct RgbConfig {
    /// Drive RGB devices.
    pub enabled: bool,
    /// Update rate of the devices.
    pub fps: u32,
    /// Global brightness (0.0–1.0).
    pub brightness: f32,
    /// Where the colours come from.
    pub source: RgbSource,
    /// Effect package used when `source = "effect"`.
    pub effect: String,
    /// Parameter overrides of the effect.
    pub effect_params: BTreeMap<String, ParamValue>,
    /// Monitor whose wallpaper is sampled when `source = "wallpaper"`.
    pub sample_monitor: usize,
    /// Turn LEDs off while the session is locked or the displays sleep.
    pub off_when_idle: bool,
    /// Flash this colour per workspace index when switching workspaces (empty = disabled).
    pub workspace_colors: Vec<Color>,
    /// Connection to an OpenRGB SDK server.
    pub openrgb: OpenRgbServer,
    /// Explicitly configured devices.
    pub devices: Vec<RgbDevice>,
}

impl Default for RgbConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            fps: 30,
            brightness: 1.0,
            source: RgbSource::Effect,
            effect: "rainbow".into(),
            effect_params: BTreeMap::new(),
            sample_monitor: 0,
            off_when_idle: true,
            workspace_colors: Vec::new(),
            openrgb: OpenRgbServer::default(),
            devices: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn param_values() {
        assert_eq!(ParamValue::Number(2.5).to_vec4(), [2.5, 0.0, 0.0, 0.0]);
        assert_eq!(ParamValue::Bool(true).to_vec4()[0], 1.0);
        assert_eq!(ParamValue::Text("#ff0000".into()).to_vec4(), [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(ParamValue::List(vec![1.0, 2.0]).to_vec4(), [1.0, 2.0, 0.0, 0.0]);
        let v: ParamValue = serde_json::from_str("[0.5, 0.25, 1]").unwrap();
        assert_eq!(v.to_vec4(), [0.5, 0.25, 1.0, 0.0]);
        assert_eq!(serde_json::from_str::<ParamValue>("3").unwrap(), ParamValue::Number(3.0));
        assert_eq!(serde_json::from_str::<ParamValue>("true").unwrap(), ParamValue::Bool(true));
        let err = serde_json::from_str::<ParamValue>("{}").unwrap_err().to_string();
        assert!(err.contains("a boolean, a number"), "{err}");
        let cfg: WallpaperConfig =
            toml::from_str("[params.aurora]\nspeed = 2\ntint = \"#ff8800\"\nv = [1, 0.5]\n").unwrap();
        assert_eq!(cfg.params["aurora"]["speed"], ParamValue::Number(2.0));
        assert_eq!(cfg.params["aurora"]["v"], ParamValue::List(vec![1.0, 0.5]));
    }
}
