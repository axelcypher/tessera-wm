//! The `[wallpaper]` and `[rgb]` sections: animated wallpapers and RGB device control.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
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

/// A local time of day with minute precision, written `"HH:MM"` (`"00:00"` to `"24:00"`;
/// `"24:00"` is the end of the day).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct TimeOfDay {
    minutes: u16,
}

impl TimeOfDay {
    /// Minutes in a day.
    pub const DAY: u16 = 24 * 60;

    /// The time `hours:minutes` (`None` outside `00:00..=24:00`).
    #[must_use]
    pub const fn new(hours: u16, minutes: u16) -> Option<Self> {
        if minutes >= 60 || hours > 24 || (hours == 24 && minutes != 0) {
            return None;
        }
        Some(Self { minutes: hours * 60 + minutes })
    }

    /// Minutes since midnight (`0..=1440`).
    #[must_use]
    pub const fn minutes(self) -> u16 {
        self.minutes
    }
}

impl fmt::Display for TimeOfDay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:02}:{:02}", self.minutes / 60, self.minutes % 60)
    }
}

impl FromStr for TimeOfDay {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        let err = || format!("invalid time of day '{s}' (expected HH:MM between 00:00 and 24:00, e.g. \"07:30\")");
        let (h, m) = s.trim().split_once(':').ok_or_else(err)?;
        let digits = |p: &str| (1..=2).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit());
        if !digits(h) || m.len() != 2 || !digits(m) {
            return Err(err());
        }
        let (h, m) = (h.parse().map_err(|_| err())?, m.parse().map_err(|_| err())?);
        Self::new(h, m).ok_or_else(err)
    }
}

impl Serialize for TimeOfDay {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for TimeOfDay {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}

impl JsonSchema for TimeOfDay {
    fn schema_name() -> Cow<'static, str> {
        "TimeOfDay".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "description": "A local time of day, \"HH:MM\" (00:00 to 24:00)",
            "type": "string",
            "pattern": "^\\s*([01]?[0-9]|2[0-3]):[0-5][0-9]\\s*$|^\\s*24:00\\s*$"
        })
    }
}

/// One entry of `[[wallpaper.schedule]]`: which wallpaper (or rotating playlist) to show,
/// optionally only at certain times of the day and on one monitor. The first entry that
/// matches a monitor and the current time decides; without a match, `[[wallpaper.monitors]]`
/// and `default` apply.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WallpaperSchedule {
    /// Monitor index this entry applies to (every monitor when omitted).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monitor: Option<usize>,
    /// Start of the daily time range (local time, inclusive). Needs `to`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<TimeOfDay>,
    /// End of the daily time range (exclusive). May be earlier than `from` for a range across
    /// midnight (`from = "22:00"`, `to = "06:00"`). Needs `from`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<TimeOfDay>,
    /// The wallpaper to show (or use `playlist`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wallpaper: Option<String>,
    /// Wallpapers shown in turn, each for `interval_minutes` (or use `wallpaper`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub playlist: Vec<String>,
    /// How long each playlist entry is shown, in minutes. Switches happen on the local clock
    /// (with 60: on the full hour), so every monitor and every restart agree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval_minutes: Option<u32>,
    /// Shuffle the playlist (a different order in every round, the same on every monitor).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shuffle: bool,
}

/// Wallpaper assignment for one monitor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WallpaperMonitor {
    /// Monitor index (same order as the window manager).
    pub monitor: usize,
    /// Name of the wallpaper package or scene (empty or omitted: `default` and the schedule
    /// decide, e.g. for an entry that only sets `span`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub wallpaper: String,
    /// How this monitor takes part in spanning (overrides `[wallpaper] span` for this monitor):
    /// `"desktop"` joins the desktop canvas, `"monitor"` keeps a picture of its own. Not used
    /// with `[wallpaper] span = true`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span: Option<WallpaperSpan>,
    /// Parameter overrides.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, ParamValue>,
}

/// How wallpapers are laid out over several monitors (`[wallpaper] span` and the `span` of a
/// `[[wallpaper.monitors]]` entry).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WallpaperSpan {
    /// Every monitor shows a complete wallpaper of its own (`false` or `"monitor"`; the default).
    #[default]
    Monitor,
    /// One canvas over the whole desktop (`"desktop"`): every monitor renders its own part of
    /// it, at its own resolution, so wallpapers, scenes and their time continue seamlessly from
    /// one monitor to the next (see [`crate::desktop_space`]).
    Desktop,
    /// One window over the bounding box of all monitors (`true`; the original span mode,
    /// kept for existing configurations).
    Window,
}

impl WallpaperSpan {
    /// The value as written in the file.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Monitor => "monitor",
            Self::Desktop => "desktop",
            Self::Window => "true",
        }
    }
}

impl Serialize for WallpaperSpan {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // `false` and `true` keep files written before the desktop canvas unchanged.
        match self {
            Self::Monitor => serializer.serialize_bool(false),
            Self::Window => serializer.serialize_bool(true),
            Self::Desktop => serializer.serialize_str("desktop"),
        }
    }
}

impl<'de> Deserialize<'de> for WallpaperSpan {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;

        impl serde::de::Visitor<'_> for Visitor {
            type Value = WallpaperSpan;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("\"desktop\", \"monitor\", true or false")
            }

            fn visit_bool<E: serde::de::Error>(self, v: bool) -> Result<WallpaperSpan, E> {
                Ok(if v { WallpaperSpan::Window } else { WallpaperSpan::Monitor })
            }

            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<WallpaperSpan, E> {
                match v {
                    "desktop" => Ok(WallpaperSpan::Desktop),
                    "monitor" => Ok(WallpaperSpan::Monitor),
                    other => Err(E::custom(format!(
                        "unknown span '{other}' (expected \"desktop\", \"monitor\", true or false)"
                    ))),
                }
            }
        }

        deserializer.deserialize_any(Visitor)
    }
}

impl JsonSchema for WallpaperSpan {
    fn schema_name() -> Cow<'static, str> {
        "WallpaperSpan".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "description": "How wallpapers are laid out over several monitors",
            "anyOf": [
                {
                    "description": "One canvas over the whole desktop, rendered per monitor (\"desktop\"), or a complete wallpaper per monitor (\"monitor\")",
                    "type": "string",
                    "enum": ["desktop", "monitor"]
                },
                {
                    "description": "true: one window over the bounding box of all monitors (the original span mode); false: a wallpaper per monitor",
                    "type": "boolean"
                }
            ]
        })
    }
}

/// The most image layers a scene can have.
pub const MAX_SCENE_LAYERS: usize = 4;

/// The wallpaper packages built into `tessera-fx` (a scene of the same name would hide one).
pub const BUILTIN_WALLPAPERS: &[&str] = &["aurora", "gradient", "nebula", "plasma", "spectrum", "starfield", "waves"];

/// How the image layers of a scene follow the mouse (see [`crate::parallax`]).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Parallax {
    /// Largest shift of a layer at depth 1, as a fraction of the screen size per axis
    /// (0.0–0.25; 0.03 = 3 %, about 58 px horizontally on a 1920 px wide monitor).
    pub strength: f32,
    /// Move the layers towards the cursor instead of away from it.
    pub invert: bool,
    /// Smoothing time constant in seconds: the layers cover about two thirds of the way to the
    /// new position in this time (0 = follow the cursor immediately; 0.0–5.0).
    pub smoothing: f32,
    /// Follow horizontal mouse movement.
    pub x: bool,
    /// Follow vertical mouse movement.
    pub y: bool,
}

impl Default for Parallax {
    fn default() -> Self {
        Self { strength: 0.03, invert: false, smoothing: 0.3, x: true, y: true }
    }
}

/// An image layer of a scene, drawn over the background.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WallpaperLayer {
    /// The image: a PNG (transparency is kept) or JPEG file, absolute or relative to the
    /// directory of `tessera.toml`. At most 8192 pixels per side.
    pub image: PathBuf,
    /// How strongly the layer follows the mouse: 1 = `parallax.strength`, 0 = not at all,
    /// negative = the other way round (-2.0–2.0). Layers with different depths make a 3D look.
    #[serde(default = "one")]
    pub depth: f32,
    /// Opacity (0.0–1.0).
    #[serde(default = "one")]
    pub opacity: f32,
    /// Size relative to covering the screen (0.1–10.0). 1.0 covers the whole screen (keeping
    /// the aspect ratio, cropping what does not fit, plus a margin for the parallax shift);
    /// smaller values leave the background visible around the image.
    #[serde(default = "one")]
    pub scale: f32,
    /// Position of the image centre relative to the screen centre, as a fraction of the screen
    /// size (`[x, y]`, each -1.0–1.0; `[0.0, 0.25]` is a quarter screen lower).
    #[serde(default, skip_serializing_if = "is_zero2")]
    pub offset: [f32; 2],
}

impl WallpaperLayer {
    /// A layer showing `image` with default settings.
    #[must_use]
    pub fn new(image: impl Into<PathBuf>) -> Self {
        Self { image: image.into(), depth: 1.0, opacity: 1.0, scale: 1.0, offset: [0.0; 2] }
    }

    /// The image file: `image` itself when it is absolute, otherwise relative to `base` (the
    /// directory of the configuration file).
    #[must_use]
    pub fn resolve_image(&self, base: &Path) -> PathBuf {
        if self.image.is_absolute() { self.image.clone() } else { base.join(&self.image) }
    }
}

/// How an image or video fills its area (a monitor, or the desktop canvas with
/// `span = "desktop"`); see [`crate::media`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MediaFit {
    /// Fills the area, keeping the aspect ratio; what does not fit is cut off (Windows: *Fill*).
    #[default]
    #[serde(alias = "fill")]
    Cover,
    /// The whole picture, keeping the aspect ratio; `color` around it (Windows: *Fit*).
    #[serde(alias = "fit")]
    Contain,
    /// Fills the area exactly; the aspect ratio is not kept (Windows: *Stretch*).
    Stretch,
    /// At its own size (one image pixel on one screen pixel), centred; `color` around it
    /// (Windows: *Center*).
    Center,
    /// Repeated at its own size from the top-left corner (Windows: *Tile*).
    Tile,
}

impl MediaFit {
    /// Every mode with its name in the file and an explanation.
    pub const ALL: [(Self, &'static str, &'static str); 5] = [
        (Self::Cover, "cover", "fills the area, keeping the aspect ratio; the rest is cut off (alias \"fill\")"),
        (Self::Contain, "contain", "the whole picture, keeping the aspect ratio; color around it (alias \"fit\")"),
        (Self::Stretch, "stretch", "fills the area exactly; the aspect ratio is not kept"),
        (Self::Center, "center", "at its own size, centred; color around it"),
        (Self::Tile, "tile", "repeated at its own size from the top-left corner"),
    ];

    /// The name in the file.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        Self::ALL.iter().find(|(f, ..)| *f == self).map_or("cover", |(_, name, _)| name)
    }
}

impl JsonSchema for MediaFit {
    fn schema_name() -> Cow<'static, str> {
        "MediaFit".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        let mut options: Vec<serde_json::Value> = Self::ALL
            .iter()
            .map(|(_, name, doc)| serde_json::json!({ "description": doc, "type": "string", "const": name }))
            .collect();
        for (alias, of) in [("fill", "cover"), ("fit", "contain")] {
            let doc = format!("the same as \"{of}\"");
            options.push(serde_json::json!({ "description": doc, "type": "string", "const": alias }));
        }
        json_schema!({ "description": "How an image or video fills its area", "oneOf": options })
    }
}

/// An image or video as the background of a scene (`background = { image = "…" }` or
/// `{ video = "…" }`). Exactly one of `image` and `video` is set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MediaBackground {
    /// An image file: PNG, JPEG, BMP, GIF (its first frame), TIFF or ICO, and WebP, HEIF, AVIF
    /// or JPEG XL where the codec is installed (decoded with the Windows Imaging Component). At
    /// most 8192 pixels per side and 128 MiB. Absolute or relative to the folder of
    /// `tessera.toml`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<PathBuf>,
    /// A video file that Windows can play (MP4 with H.264 everywhere; HEVC, VP9 or AV1 with
    /// their codec extensions), played in a loop without sound. Absolute or relative to the folder
    /// of `tessera.toml`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video: Option<PathBuf>,
    /// How the picture fills the area: `"cover"` (default), `"contain"`, `"stretch"`,
    /// `"center"` or `"tile"`.
    #[serde(default)]
    pub fit: MediaFit,
    /// The colour around the picture (`contain`, `center`), behind transparent images, and
    /// shown while it cannot be shown and there is no `fallback`.
    #[serde(default = "black")]
    pub color: Color,
    /// A wallpaper package shown instead while the image or video cannot be shown (a missing
    /// file, a missing codec, a damaged file). Without it, `color` is shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback: Option<String>,
}

/// The kind of a media background.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum MediaKind {
    /// A still image.
    Image,
    /// A video, played in a loop.
    Video,
}

impl MediaBackground {
    /// An image background with default settings.
    #[must_use]
    pub fn image(path: impl Into<PathBuf>) -> Self {
        Self { image: Some(path.into()), video: None, fit: MediaFit::Cover, color: Color::BLACK, fallback: None }
    }

    /// A video background with default settings.
    #[must_use]
    pub fn video(path: impl Into<PathBuf>) -> Self {
        Self { image: None, video: Some(path.into()), fit: MediaFit::Cover, color: Color::BLACK, fallback: None }
    }

    /// The image or the video (the image if both are set, which validation refuses).
    #[must_use]
    pub fn source(&self) -> Option<(MediaKind, &Path)> {
        match (&self.image, &self.video) {
            (Some(p), _) if !p.as_os_str().is_empty() => Some((MediaKind::Image, p)),
            (_, Some(p)) if !p.as_os_str().is_empty() => Some((MediaKind::Video, p)),
            _ => None,
        }
    }

    /// The file: absolute, or relative to `base` (the folder of the configuration file).
    #[must_use]
    pub fn resolve(&self, base: &Path) -> Option<(MediaKind, PathBuf)> {
        self.source().map(|(kind, p)| (kind, if p.is_absolute() { p.to_path_buf() } else { base.join(p) }))
    }

    /// The fallback package, if one is named.
    #[must_use]
    pub fn fallback_package(&self) -> Option<&str> {
        self.fallback.as_deref().map(str::trim).filter(|f| !f.is_empty())
    }
}

/// The background of a scene: a wallpaper package (`background = "aurora"`), or an image or a
/// video (`background = { image = "lake.jpg", fit = "cover" }`).
#[derive(Debug, Clone, PartialEq)]
pub enum SceneBackground {
    /// A wallpaper package, by name.
    Package(String),
    /// An image or a video.
    Media(MediaBackground),
}

impl SceneBackground {
    /// The wallpaper package that is rendered: the background package, or the media's fallback.
    #[must_use]
    pub fn package(&self) -> Option<&str> {
        match self {
            Self::Package(name) => Some(name.trim()),
            Self::Media(m) => m.fallback_package(),
        }
    }

    /// The image or video, if the background is one.
    #[must_use]
    pub const fn media(&self) -> Option<&MediaBackground> {
        match self {
            Self::Package(_) => None,
            Self::Media(m) => Some(m),
        }
    }
}

impl From<&str> for SceneBackground {
    fn from(name: &str) -> Self {
        Self::Package(name.to_owned())
    }
}

impl Serialize for SceneBackground {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Package(name) => serializer.serialize_str(name),
            Self::Media(m) => m.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for SceneBackground {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;

        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = SceneBackground;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("the name of a wallpaper package, or a table with image or video")
            }

            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<SceneBackground, E> {
                Ok(SceneBackground::Package(v.to_owned()))
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(self, map: A) -> Result<SceneBackground, A::Error> {
                // The table's own errors (unknown keys, wrong types) are reported as they are.
                MediaBackground::deserialize(serde::de::value::MapAccessDeserializer::new(map))
                    .map(SceneBackground::Media)
            }
        }

        deserializer.deserialize_any(Visitor)
    }
}

impl JsonSchema for SceneBackground {
    fn schema_name() -> Cow<'static, str> {
        "SceneBackground".into()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        let media = generator.subschema_for::<MediaBackground>();
        json_schema!({
            "description": "The background of a scene: the name of a wallpaper package, or an image or a video",
            "anyOf": [
                { "description": "The name of a wallpaper package", "type": "string" },
                media
            ]
        })
    }
}

/// A composed wallpaper, `[wallpaper.scenes.<name>]`: a background with image layers on top that
/// move with the mouse (parallax). The name of a scene is used like a wallpaper name (in
/// `default`, `[[wallpaper.monitors]]`, schedules and playlists, `tesserac fx wallpaper`); a
/// scene replaces a package of the same name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WallpaperScene {
    /// The background: the name of a wallpaper package, or an image or a video
    /// (`{ image = "…" }`, `{ video = "…" }` with `fit`, `color`, `fallback`).
    pub background: SceneBackground,
    /// Parameter overrides of the background package (applied over
    /// `[wallpaper.params.<background>]`); with an image or video, of its `fallback`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, ParamValue>,
    /// How the layers follow the mouse.
    #[serde(default)]
    pub parallax: Parallax,
    /// Image layers over the background, back to front (at most 4).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub layers: Vec<WallpaperLayer>,
}

/// The `[wallpaper]` section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
#[allow(clippy::struct_excessive_bools)]
pub struct WallpaperConfig {
    /// Show animated wallpapers.
    pub enabled: bool,
    /// Frames per second (lower = less GPU usage).
    #[schemars(range(min = 1, max = 240))]
    pub fps: u32,
    /// Internal render resolution relative to the monitor (0.1–1.0).
    #[schemars(range(min = 0.1, max = 1.0))]
    pub render_scale: f32,
    /// Upper limit of the internal render height in pixels (0 = no limit). Larger monitors
    /// render at a lower internal resolution and are scaled up (a 4K monitor renders at 1080p
    /// with the default), which keeps the GPU load of soft, shader-generated wallpapers
    /// independent of the monitor resolution.
    pub max_render_height: u32,
    /// How wallpapers are laid out over several monitors: `false` (or `"monitor"`) shows a
    /// complete wallpaper on every monitor, `"desktop"` one seamless canvas over all monitors
    /// (each renders its own part), `true` one window over the bounding box of all monitors
    /// (the original span mode).
    pub span: WallpaperSpan,
    /// Wallpaper used for monitors without an explicit assignment.
    pub default: String,
    /// Explicit wallpaper assignments per monitor.
    pub monitors: Vec<WallpaperMonitor>,
    /// Time-of-day schedules and rotating playlists (the first matching entry wins).
    pub schedule: Vec<WallpaperSchedule>,
    /// Parameter overrides per wallpaper name.
    pub params: BTreeMap<String, BTreeMap<String, ParamValue>>,
    /// Composed wallpapers: a background with image layers that follow the mouse.
    pub scenes: BTreeMap<String, WallpaperScene>,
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
    /// Capture system audio for audio reactive wallpapers (and audio widgets).
    pub audio: bool,
    /// The output device whose sound is captured: a part of its name as Windows shows it (e.g.
    /// `"Speakers"` or `"USB"`, not case sensitive) or its full endpoint id; empty = the default
    /// output device. `tesserac fx status` lists the names of the active output devices
    /// (`audio.capture.devices`). It applies to everything audio reactive (one capture feeds
    /// every wallpaper and widget). When no active output device matches, the default one is
    /// captured and a warning is logged.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub audio_device: String,
    /// Widgets drawn over the wallpaper on chosen monitors, e.g. an audio trace that jumps with
    /// the music like a heart monitor.
    pub widgets: Vec<crate::widget::WallpaperWidget>,
}

impl Default for WallpaperConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            fps: 30,
            render_scale: 1.0,
            max_render_height: 1080,
            span: WallpaperSpan::Monitor,
            default: "aurora".into(),
            monitors: Vec::new(),
            schedule: Vec::new(),
            params: BTreeMap::new(),
            scenes: BTreeMap::new(),
            directories: Vec::new(),
            pause_on_fullscreen: true,
            pause_on_battery: true,
            pause_when_covered: true,
            pause_on_lock: true,
            audio: true,
            audio_device: String::new(),
            widgets: Vec::new(),
        }
    }
}

impl WallpaperConfig {
    /// How monitor `index` takes part in spanning: [`WallpaperSpan::Window`] for every monitor
    /// with `span = true`; otherwise the `span` of its `[[wallpaper.monitors]]` entry, or
    /// `[wallpaper] span`.
    #[must_use]
    pub fn monitor_span(&self, index: usize) -> WallpaperSpan {
        if self.span == WallpaperSpan::Window {
            return WallpaperSpan::Window;
        }
        self.monitors
            .iter()
            .find(|m| m.monitor == index)
            .and_then(|m| m.span)
            .filter(|s| *s != WallpaperSpan::Window)
            .unwrap_or(self.span)
    }

    /// The desktop canvas of `monitors` (index and rectangle in desktop pixels): the bounding
    /// box of those that take part in it ([`Self::monitor_span`] is `"desktop"`). Empty when
    /// none does.
    #[must_use]
    pub fn desktop_canvas(
        &self,
        monitors: impl IntoIterator<Item = (usize, tessera_core::Rect)>,
    ) -> crate::desktop_space::DesktopCanvas {
        crate::desktop_space::DesktopCanvas::bounding(
            monitors
                .into_iter()
                .filter(|(index, _)| self.monitor_span(*index) == WallpaperSpan::Desktop)
                .map(|(_, r)| r),
        )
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
    /// Sample what the monitor shows (screen ambience; DXGI desktop duplication).
    Screen,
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
    /// Nanoleaf panels (Light Panels, Canvas, Shapes, Elements, Lines) via the local
    /// OpenAPI and its UDP streaming mode; every panel is one LED.
    Nanoleaf,
    /// A Govee light with "LAN Control" enabled (Govee LAN API, UDP); one colour per light.
    Govee,
    /// A QMK keyboard whose firmware contains Tessera's RGB module (raw HID, see docs/rgb.md);
    /// every LED of its RGB matrix is driven individually, at the positions the firmware reports.
    Qmk,
    /// A Roccat Kone Aimo or Kone Aimo Remastered mouse (USB HID, see docs/rgb.md); its eleven
    /// LEDs (scroll wheel, side strips, rear corners) at their positions on the mouse.
    Roccat,
    /// A Corsair liquid cooler (USB HID, see docs/rgb.md): a Hydro Platinum, Pro XT or iCUE Elite
    /// RGB (the LEDs of the pump head, and of the fans of the Platinum models), or a CoolIT-made
    /// H80i, H100i, H100i GT, H110i or H110i GT (the pump LED). The family follows from the
    /// product id.
    CorsairHydro,
    /// A HyperX microphone (USB HID, see docs/rgb.md): a QuadCast S or DuoCast (two LEDs: the
    /// upper and the lower zone) or a QuadCast 2 S (108 LEDs), driven through its LED controller.
    HyperxMic,
    /// The RGB Fusion 2 controller of a Gigabyte mainboard (USB HID, see docs/rgb.md): one
    /// device per zone, an addressable D_LED header (`zone = "D_LED1"`, `led_count`) or a fixed
    /// zone of the board (`zone = "LED1"`, one colour); without `zone` the board's fixed zones.
    GigabyteFusion2,
}

/// The keys of `[[rgb.devices]]` that only some backends read (see [`RgbBackend::fields`]); the
/// other keys (name, backend, enabled, the placement, the LED layout and the calibration) apply
/// to every device.
pub const RGB_BACKEND_KEYS: [&str; 8] =
    ["host", "port", "token", "layout_file", "match", "zone", "led_count", "razer_device"];

impl RgbBackend {
    /// Every backend, in declaration order.
    pub const ALL: [Self; 10] = [
        Self::Openrgb,
        Self::Wled,
        Self::Razer,
        Self::Nanoleaf,
        Self::Govee,
        Self::Qmk,
        Self::Roccat,
        Self::CorsairHydro,
        Self::HyperxMic,
        Self::GigabyteFusion2,
    ];

    /// The name as written in the file (`backend = "corsair-hydro"`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Openrgb => "openrgb",
            Self::Wled => "wled",
            Self::Razer => "razer",
            Self::Nanoleaf => "nanoleaf",
            Self::Govee => "govee",
            Self::Qmk => "qmk",
            Self::Roccat => "roccat",
            Self::CorsairHydro => "corsair-hydro",
            Self::HyperxMic => "hyperx-mic",
            Self::GigabyteFusion2 => "gigabyte-fusion2",
        }
    }

    /// The backend called `name` in the file.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|b| b.name() == name)
    }

    /// The name of the backend in messages and the settings app ("Corsair Hydro").
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Openrgb => "OpenRGB",
            Self::Wled => "WLED",
            Self::Razer => "Razer",
            Self::Nanoleaf => "Nanoleaf",
            Self::Govee => "Govee",
            Self::Qmk => "QMK",
            Self::Roccat => "Roccat",
            Self::CorsairHydro => "Corsair Hydro",
            Self::HyperxMic => "HyperX microphone",
            Self::GigabyteFusion2 => "Gigabyte Fusion 2",
        }
    }

    /// The keys of [`RGB_BACKEND_KEYS`] this backend reads, as written in the file. What
    /// `tessera-rgb` takes from a device of the backend (`spec.rs`, the workers); the validation
    /// warns about the other ones, the settings app shows only these.
    ///
    /// * OpenRGB: the server (`host`, `port`, falling back to `[rgb.openrgb]`), the controller
    ///   (`match`, falling back to `name`) and one of its zones (`zone`); the LED count comes from
    ///   the controller.
    /// * WLED: `host`, `port`, `zone` (a segment of the controller: several devices then drive one
    ///   segment each of the same strip) and `led_count` (of the whole strip, queried from the
    ///   controller when omitted; a zone's LED count comes from its segment).
    /// * Razer: `razer_device` (the Chroma SDK runs on this PC).
    /// * Nanoleaf: `host`, `port` and the API `token`.
    /// * Govee: `host`, `port` and `led_count` (the sampled points).
    /// * QMK: `match` and `layout_file`; Roccat, Corsair Hydro, HyperX microphones: `match` (USB;
    ///   the LED count comes from the device).
    /// * Gigabyte Fusion 2: `match`, `zone` and `led_count` (of a D_LED header).
    #[must_use]
    pub const fn fields(self) -> &'static [&'static str] {
        match self {
            Self::Openrgb => &["host", "port", "match", "zone"],
            Self::Wled => &["host", "port", "zone", "led_count"],
            Self::Govee => &["host", "port", "led_count"],
            Self::Razer => &["razer_device"],
            Self::Nanoleaf => &["host", "port", "token"],
            Self::Qmk => &["match", "layout_file"],
            Self::Roccat | Self::CorsairHydro | Self::HyperxMic => &["match"],
            Self::GigabyteFusion2 => &["match", "zone", "led_count"],
        }
    }

    /// Whether a device of this backend reads the key `key` of `[[rgb.devices]]` (every key that
    /// is not one of [`RGB_BACKEND_KEYS`] applies to all backends).
    #[must_use]
    pub fn uses(self, key: &str) -> bool {
        !RGB_BACKEND_KEYS.contains(&key) || self.fields().contains(&key)
    }

    /// Whether the device is a USB device on this PC (selected with `match`, no network address).
    #[must_use]
    pub const fn is_usb(self) -> bool {
        matches!(self, Self::Qmk | Self::Roccat | Self::CorsairHydro | Self::HyperxMic | Self::GigabyteFusion2)
    }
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
    /// Around the edge of the rectangle (e.g. a monitor backlight), clockwise from the corner
    /// `start_corner` (default: top-left).
    Ring,
    /// On the ellipse inscribed in the rectangle (fans, round lamps), clockwise from the top;
    /// `rotation` moves the first LED.
    Circle,
    /// At the positions listed in `leds` (relative to the rectangle).
    Custom,
    /// Rows of `columns` LEDs, row by row from the top-left corner (an LED matrix panel).
    Matrix,
    /// Every LED at the centre of the rectangle (a lamp or a single LED that shows one colour).
    Point,
}

/// A corner of a device rectangle: where a `ring` starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Corner {
    /// The top-left corner.
    #[default]
    TopLeft,
    /// The top-right corner.
    TopRight,
    /// The bottom-right corner.
    BottomRight,
    /// The bottom-left corner.
    BottomLeft,
}

impl Corner {
    /// Every corner, clockwise from the top-left one.
    pub const ALL: [Self; 4] = [Self::TopLeft, Self::TopRight, Self::BottomRight, Self::BottomLeft];

    /// The corner as written in the file (`"top-right"`).
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::TopLeft => "top-left",
            Self::TopRight => "top-right",
            Self::BottomRight => "bottom-right",
            Self::BottomLeft => "bottom-left",
        }
    }

    /// How many edges of the rectangle lie between the top-left corner and this one, going
    /// clockwise.
    #[must_use]
    pub const fn clockwise_edges(self) -> u8 {
        match self {
            Self::TopLeft => 0,
            Self::TopRight => 1,
            Self::BottomRight => 2,
            Self::BottomLeft => 3,
        }
    }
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
    /// Host of a WLED, Nanoleaf or Govee device, or of an OpenRGB server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    /// Port of the device or OpenRGB server (default: the backend's standard port).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    /// Nanoleaf: the auth token of the local OpenAPI (see docs/rgb.md for pairing).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    /// QMK: path of the keyboard's `keyboard.json` (or `info.json`) in the QMK sources; its
    /// `rgb_matrix.layout` gives the LED positions of keyboards with SignalRGB's firmware module,
    /// which does not report them (Tessera's module does).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout_file: Option<String>,
    /// OpenRGB: controller name to match (defaults to `name`); "Name #2" picks the second of
    /// several controllers called "Name" (as they are listed when added automatically). QMK,
    /// Roccat, Corsair Hydro, HyperX microphones, Gigabyte Fusion 2: text matched against the
    /// device's manufacturer and product name, or `vid:pid` in hex (e.g. `"feed:6060"`); without
    /// it, the first suitable device is used.
    #[serde(default, rename = "match", skip_serializing_if = "Option::is_none")]
    pub matcher: Option<String>,
    /// OpenRGB: restrict to one zone of the controller. Gigabyte Fusion 2: the zone this device
    /// drives, `D_LED1`–`D_LED4` (an addressable header) or `LED1`–`LED8` (a fixed zone of the
    /// board, one colour); without it the board's fixed zones. WLED: one segment of the
    /// controller, by its name or its number (`0`, `1`, …); its LEDs are read from the
    /// controller. Several devices with the same `host` and a zone each split one strip, and each
    /// is placed on its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zone: Option<String>,
    /// WLED: number of LEDs (queried from the controller when omitted; not used with `zone`,
    /// whose LEDs come from the segment). Govee: number of
    /// points sampled and averaged into the light's single colour (default 1, the centre).
    /// Gigabyte Fusion 2 D_LED zones: the number of LEDs on the strip (at most 1024 on the ITE
    /// 8297, 256 on the 5702, 5711 and 8950).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 10_000))]
    pub led_count: Option<u32>,
    /// Razer: device category.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub razer_device: Option<RazerDevice>,
    /// Horizontal position of the left edge on the canvas (−1.0–2.0; 0.0–1.0 is on the canvas,
    /// which covers the wallpaper). Not used with `position`.
    #[serde(default)]
    #[schemars(range(min = -1.0, max = 2.0))]
    pub x: f32,
    /// Vertical position of the top edge on the canvas (−1.0–2.0). Not used with `position`.
    #[serde(default)]
    #[schemars(range(min = -1.0, max = 2.0))]
    pub y: f32,
    /// Width on the canvas (0.0–4.0; 1.0 = the whole canvas). Not used with `position`.
    #[serde(default = "one")]
    #[schemars(range(min = 0.0, max = 4.0))]
    pub width: f32,
    /// Height on the canvas (0.0–4.0; 1.0 = the whole canvas). Not used with `position`.
    #[serde(default = "tenth")]
    #[schemars(range(min = 0.0, max = 4.0))]
    pub height: f32,
    /// Places the device on the desktop: the top-left corner `[x, y]` of its rectangle in
    /// desktop pixels (the coordinates of the monitors in Windows, origin at the top-left corner
    /// of the primary monitor; negative left of and above it). Replaces `x`, `y`, `width` and
    /// `height`; needs `size`. The settings app's device layout writes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<[f32; 2]>,
    /// With `position`: the size `[width, height]` of the device rectangle in desktop pixels,
    /// before `rotation`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<[f32; 2]>,
    /// How the LEDs are laid out within the rectangle.
    #[serde(default)]
    pub layout: LedLayout,
    /// `layout = "ring"`: the corner of the rectangle where the first LED sits; the LEDs run
    /// clockwise from it (`reverse` makes them run counter-clockwise).
    #[serde(default, skip_serializing_if = "is_top_left")]
    pub start_corner: Corner,
    /// `layout = "matrix"`: LEDs per row (default: as many as make the matrix about square).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(range(min = 1, max = 10_000))]
    pub columns: Option<u32>,
    /// `layout = "custom"`: the position of every LED in LED order, `[x, y]` relative to the
    /// rectangle (`[0, 0]` = top-left corner, `[1, 1]` = bottom-right corner). LEDs beyond the
    /// list sample the centre of the rectangle.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub leds: Vec<[f32; 2]>,
    /// Rotates the LED positions clockwise around the centre of the rectangle, in degrees
    /// (on the physical canvas, so a 90° turn of a horizontal strip makes it vertical). With
    /// `position` the whole device turns.
    #[serde(default, skip_serializing_if = "is_zero")]
    #[schemars(range(min = -360.0, max = 360.0))]
    pub rotation: f32,
    /// Reverse the LED order.
    #[serde(default)]
    pub reverse: bool,
    /// Mirror the LED positions left to right inside the rectangle (before `rotation`), e.g. for
    /// a device seen from behind.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flip_x: bool,
    /// Mirror the LED positions top to bottom inside the rectangle (before `rotation`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flip_y: bool,
    /// Per-device brightness multiplier.
    #[serde(default = "one")]
    #[schemars(range(min = 0.0, max = 1.0))]
    pub brightness: f32,
    /// Gamma correction exponent.
    #[serde(default = "gamma")]
    #[schemars(range(min = 0.1, max = 5.0))]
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
const fn black() -> Color {
    Color::BLACK
}
#[allow(clippy::trivially_copy_pass_by_ref, reason = "signature required by skip_serializing_if")]
fn is_top_left(c: &Corner) -> bool {
    *c == Corner::TopLeft
}
#[allow(clippy::trivially_copy_pass_by_ref, reason = "signature required by skip_serializing_if")]
fn is_zero(v: &f32) -> bool {
    *v == 0.0
}
#[allow(clippy::trivially_copy_pass_by_ref, reason = "signature required by skip_serializing_if")]
fn is_zero2(v: &[f32; 2]) -> bool {
    *v == [0.0; 2]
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
    #[schemars(range(min = 1, max = 120))]
    pub fps: u32,
    /// Global brightness (0.0–1.0).
    #[schemars(range(min = 0.0, max = 1.0))]
    pub brightness: f32,
    /// Where the colours come from.
    pub source: RgbSource,
    /// Effect package used when `source = "effect"`.
    pub effect: String,
    /// Parameter overrides of the effect.
    pub effect_params: BTreeMap<String, ParamValue>,
    /// Monitor whose wallpaper (`source = "wallpaper"`) or picture (`source = "screen"`) is
    /// sampled.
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

/// A zone of a Gigabyte RGB Fusion 2 controller, as named by `zone` of a `gigabyte-fusion2`
/// device (indices count from 0).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Fusion2Zone {
    /// An addressable header, `D_LED1`–`D_LED4` (0–3).
    Strip(u8),
    /// A fixed zone of the board (one colour), `LED1`–`LED8` (0–7).
    Fixed(u8),
}

/// Largest LED count of a Fusion 2 D_LED header (the ITE 8297; the 5702, 5711 and 8950 drive at
/// most 256, checked when the controller is known).
pub const FUSION2_MAX_LEDS: u32 = 1024;

impl Fusion2Zone {
    /// Every zone name in its canonical spelling: the addressable headers `D_LED1`–`D_LED4`,
    /// then the fixed zones `LED1`–`LED8`.
    pub const NAMES: [&'static str; 12] =
        ["D_LED1", "D_LED2", "D_LED3", "D_LED4", "LED1", "LED2", "LED3", "LED4", "LED5", "LED6", "LED7", "LED8"];

    /// Parses a zone name: `D_LED1`–`D_LED4` or `LED1`–`LED8`, ignoring case, spaces, `_` and
    /// `-` (`"d_led1"`, `"DLED 1"`, `"led5"`).
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let name: String =
            text.chars().filter(|c| !matches!(c, ' ' | '_' | '-')).collect::<String>().to_ascii_lowercase();
        let number = |rest: &str, max: u8| rest.parse::<u8>().ok().filter(|n| (1..=max).contains(n)).map(|n| n - 1);
        if let Some(rest) = name.strip_prefix("dled") {
            number(rest, 4).map(Self::Strip)
        } else {
            name.strip_prefix("led").and_then(|rest| number(rest, 8)).map(Self::Fixed)
        }
    }
}

impl std::fmt::Display for Fusion2Zone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Strip(i) => write!(f, "D_LED{}", u16::from(*i) + 1),
            Self::Fixed(i) => write!(f, "LED{}", u16::from(*i) + 1),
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

    /// `false` and `true` keep their meaning (existing files look as before), `"desktop"` and
    /// `"monitor"` are new; files are written back the way they were.
    #[test]
    fn span_modes() {
        let parse = |s: &str| toml::from_str::<WallpaperConfig>(s).map(|c| c.span);
        assert_eq!(parse("").unwrap(), WallpaperSpan::Monitor, "the default is a wallpaper per monitor");
        assert_eq!(parse("span = false").unwrap(), WallpaperSpan::Monitor);
        assert_eq!(parse("span = true").unwrap(), WallpaperSpan::Window, "the original span mode");
        assert_eq!(parse("span = \"desktop\"").unwrap(), WallpaperSpan::Desktop);
        assert_eq!(parse("span = \"monitor\"").unwrap(), WallpaperSpan::Monitor);
        let e = parse("span = \"all\"").unwrap_err().to_string();
        assert!(e.contains("unknown span 'all'"), "{e}");
        assert!(parse("span = 1").unwrap_err().to_string().contains("\"desktop\", \"monitor\", true or false"));
        let written = |span| toml::to_string(&WallpaperConfig { span, ..WallpaperConfig::default() }).unwrap();
        assert!(written(WallpaperSpan::Monitor).contains("span = false\n"));
        assert!(written(WallpaperSpan::Window).contains("span = true\n"));
        assert!(written(WallpaperSpan::Desktop).contains("span = \"desktop\"\n"));
        let schema = serde_json::to_string(&schemars::schema_for!(WallpaperSpan)).unwrap();
        assert!(schema.contains("\"desktop\"") && schema.contains("boolean"), "{schema}");
    }

    /// A background is a package name or an image/video table, and is written back the way it
    /// was read.
    #[test]
    fn scene_backgrounds() {
        let scene = |s: &str| toml::from_str::<WallpaperScene>(s).map(|s| s.background);
        assert_eq!(scene("background = \"aurora\"").unwrap(), SceneBackground::from("aurora"));
        let media = scene("background = { video = \"sea.mp4\", fit = \"tile\", color = \"#ff0000\" }").unwrap();
        let SceneBackground::Media(m) = &media else { panic!("{media:?}") };
        assert_eq!(m.source(), Some((MediaKind::Video, Path::new("sea.mp4"))));
        assert_eq!((m.fit, m.color, m.fallback_package()), (MediaFit::Tile, Color::rgb(255, 0, 0), None));
        assert_eq!(media.package(), None, "nothing to compile without a fallback");
        let image = MediaBackground::image("a.png");
        assert_eq!((image.fit, image.color), (MediaFit::Cover, Color::BLACK), "the defaults");
        assert_eq!(image.resolve(Path::new("C:\\cfg")).map(|(k, _)| k), Some(MediaKind::Image));
        let written = toml::to_string(&WallpaperScene {
            background: SceneBackground::Media(MediaBackground::video("sea.mp4")),
            params: BTreeMap::new(),
            parallax: Parallax::default(),
            layers: Vec::new(),
        })
        .unwrap();
        let back: WallpaperScene = toml::from_str(&written).unwrap();
        assert_eq!(back.background, SceneBackground::Media(MediaBackground::video("sea.mp4")), "{written}");
        for (name, fit) in [("fill", MediaFit::Cover), ("fit", MediaFit::Contain), ("center", MediaFit::Center)] {
            let parsed: MediaFit = serde_json::from_value(serde_json::json!(name)).unwrap();
            assert_eq!(parsed, fit);
        }
        assert_eq!(MediaFit::Stretch.as_str(), "stretch");
        let schema = serde_json::to_string(&schemars::schema_for!(WallpaperScene)).unwrap();
        for word in ["MediaBackground", "\"fill\"", "\"tile\"", "wallpaper package"] {
            assert!(schema.contains(word), "{word}: {schema}");
        }
    }

    #[test]
    fn monitor_spans() {
        let cfg: WallpaperConfig = toml::from_str(
            "span = \"desktop\"\n[[monitors]]\nmonitor = 1\nspan = \"monitor\"\n\
             [[monitors]]\nmonitor = 2\nwallpaper = \"plasma\"\n[[monitors]]\nmonitor = 3\nspan = true\n",
        )
        .unwrap();
        assert_eq!(cfg.monitors[0].wallpaper, "", "an entry may set span alone");
        let spans: Vec<WallpaperSpan> = (0..5).map(|i| cfg.monitor_span(i)).collect();
        use WallpaperSpan::{Desktop, Monitor, Window};
        assert_eq!(spans, [Desktop, Monitor, Desktop, Desktop, Desktop], "true per monitor is ignored");
        let per_monitor = WallpaperConfig { span: Monitor, ..cfg.clone() };
        let entry =
            |m: usize, s| WallpaperMonitor { monitor: m, wallpaper: String::new(), span: s, params: BTreeMap::new() };
        let joined =
            WallpaperConfig { monitors: vec![entry(0, Some(Desktop)), entry(1, Some(Desktop))], ..per_monitor };
        assert_eq!((0..3).map(|i| joined.monitor_span(i)).collect::<Vec<_>>(), [Desktop, Desktop, Monitor]);
        // The canvas covers exactly the monitors that take part.
        let rects = [
            (0, tessera_core::Rect::new(0, 0, 1920, 1080)),
            (1, tessera_core::Rect::new(1920, -200, 2560, 1440)),
            (2, tessera_core::Rect::new(-1080, 0, 1080, 1920)),
        ];
        assert_eq!(joined.desktop_canvas(rects).rect, tessera_core::Rect::new(0, -200, 4480, 1440));
        assert_eq!(cfg.desktop_canvas(rects).rect, tessera_core::Rect::new(-1080, 0, 3000, 1920), "1 keeps its own");
        assert!(WallpaperConfig::default().desktop_canvas(rects).rect.is_empty(), "no canvas without \"desktop\"");
        let window = WallpaperConfig { span: Window, ..cfg };
        assert!((0..4).all(|i| window.monitor_span(i) == Window), "one window covers every monitor");
    }

    #[test]
    fn times_of_day() {
        let t = |s: &str| s.parse::<TimeOfDay>();
        assert_eq!(t("07:30").map(TimeOfDay::minutes), Ok(450));
        assert_eq!(t(" 7:05 ").map(TimeOfDay::minutes), Ok(425));
        assert_eq!(t("00:00").map(TimeOfDay::minutes), Ok(0));
        assert_eq!(t("24:00").map(TimeOfDay::minutes), Ok(1440));
        for bad in ["24:01", "25:00", "7:5", "07:60", "0730", "", "07:30:00", "-1:00", "+7:00", "ab:cd"] {
            let e = t(bad).unwrap_err();
            assert!(e.contains("HH:MM"), "{bad}: {e}");
        }
        assert_eq!(TimeOfDay::new(7, 5).unwrap().to_string(), "07:05");
        let schedule: WallpaperSchedule =
            toml::from_str("from = \"22:00\"\nto = \"06:00\"\nplaylist = [\"a\", \"b\"]\ninterval_minutes = 30\n")
                .unwrap();
        assert_eq!(schedule.from, TimeOfDay::new(22, 0));
        assert_eq!(schedule.to.map(|t| t.to_string()), Some("06:00".into()));
        assert_eq!(toml::to_string(&schedule).unwrap().lines().next(), Some("from = \"22:00\""));
        let err = toml::from_str::<WallpaperSchedule>("from = \"25:00\"").unwrap_err().to_string();
        assert!(err.contains("invalid time of day '25:00'"), "{err}");
        let schema = serde_json::to_string(&schemars::schema_for!(TimeOfDay)).unwrap();
        assert!(schema.contains("HH:MM"), "{schema}");
    }

    #[test]
    fn fusion2_zones() {
        let z = Fusion2Zone::parse;
        assert_eq!(z("D_LED1"), Some(Fusion2Zone::Strip(0)));
        assert_eq!(z(" dled 4 "), Some(Fusion2Zone::Strip(3)));
        assert_eq!(z("D-LED2"), Some(Fusion2Zone::Strip(1)));
        assert_eq!(z("LED1"), Some(Fusion2Zone::Fixed(0)));
        assert_eq!(z("led8"), Some(Fusion2Zone::Fixed(7)));
        for bad in ["", "D_LED0", "D_LED5", "LED0", "LED9", "LED", "ARGB1", "LED1x", "LED-1-1"] {
            assert_eq!(z(bad), None, "{bad}");
        }
        assert_eq!(Fusion2Zone::Strip(1).to_string(), "D_LED2");
        assert_eq!(Fusion2Zone::Fixed(4).to_string(), "LED5");
        let d: RgbDevice = toml::from_str("name = \"m\"\nbackend = \"gigabyte-fusion2\"\nzone = \"D_LED1\"").unwrap();
        assert_eq!(d.backend, RgbBackend::GigabyteFusion2);
        for name in Fusion2Zone::NAMES {
            assert_eq!(z(name).map(|zone| zone.to_string()).as_deref(), Some(name), "canonical spelling");
        }
    }

    /// The keys of every backend are keys of `[[rgb.devices]]`, and `ALL` lists every backend
    /// once, with its name in the file.
    #[test]
    fn backend_fields() {
        let schema = serde_json::to_value(schemars::schema_for!(RgbDevice)).unwrap();
        let keys: Vec<&str> = schema["properties"].as_object().unwrap().keys().map(String::as_str).collect();
        for key in RGB_BACKEND_KEYS {
            assert!(keys.contains(&key), "{key} is a key of [[rgb.devices]]");
        }
        let names: Vec<String> =
            RgbBackend::ALL.iter().map(|b| serde_json::to_value(b).unwrap().as_str().unwrap().to_owned()).collect();
        let mut unique = names.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), 10, "{names:?}");
        let variants = schema["$defs"]["RgbBackend"]["oneOf"].as_array().map_or(0, Vec::len);
        assert_eq!(variants, RgbBackend::ALL.len(), "ALL lists every backend");
        for (backend, name) in RgbBackend::ALL.into_iter().zip(&names) {
            assert_eq!(backend.name(), name);
            assert_eq!(RgbBackend::from_name(name), Some(backend));
        }
        assert_eq!(RgbBackend::from_name("roccat-kone"), None);
        for backend in RgbBackend::ALL {
            assert!(backend.fields().iter().all(|f| RGB_BACKEND_KEYS.contains(f)), "{backend:?}");
            assert!(backend.uses("name") && backend.uses("layout") && backend.uses("white_point"));
            assert_eq!(backend.uses("match"), backend.is_usb() || backend == RgbBackend::Openrgb, "{backend:?}");
            assert_eq!(backend.uses("host"), backend.uses("port"), "{backend:?}");
        }
        assert!(!RgbBackend::CorsairHydro.uses("razer_device") && !RgbBackend::HyperxMic.uses("token"));
        // docs/rgb.md lists the same keys per backend.
        let doc = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/rgb.md")).unwrap();
        for backend in RgbBackend::ALL {
            let keys: Vec<String> = backend.fields().iter().map(|k| format!("`{k}`")).collect();
            let row = format!("| {:<18} | {} |", format!("`{}`", backend.name()), keys.join(", "));
            assert!(doc.contains(&row), "docs/rgb.md: {row}");
        }
        assert!(RgbBackend::GigabyteFusion2.uses("zone") && !RgbBackend::Roccat.uses("zone"));
    }
}
