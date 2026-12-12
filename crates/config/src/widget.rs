//! `[[wallpaper.widgets]]`: widgets drawn over the wallpaper on chosen monitors.
//!
//! Every entry has a `kind`, the settings every kind shares (`name`, `enabled`, `monitors`,
//! `position`, `color`, `opacity`) and the settings of its kind. The kinds are `audio-trace`, a
//! heart monitor trace that jumps with the music ([`crate::trace`] is its behaviour), and
//! `lyrics`, the line of the playing song built up word by word as it is sung (drawn by
//! `tessera-fx` with the lyrics of `tessera-lyrics`, like the bar's `lyrics` widget), and the
//! homelab *status tiles* (`kubernetes`, `glances`, `crontab-ui`, `backup-ui`, `gatus`, `argocd`,
//! `komodo`): one tile per widget with the figures of one system, fetched by `tessera-fx` with
//! `tessera-homelab` ([`WidgetKind::is_tile`]). The settings of a kind are fields of [`WallpaperWidget`] like the backend specific fields of an
//! RGB device, with a note in their documentation which kind uses them;
//! [`WallpaperWidget::unused_keys`] names those a widget sets although its kind does not read
//! them.

use std::borrow::Cow;
use std::fmt;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use tessera_core::Color;

use crate::bar::{BarMonitor, LyricsFallback, LyricsReveal, MonitorFacts};
use crate::secret::SecretRef;

/// The most widgets `[[wallpaper.widgets]]` may list.
pub const MAX_WIDGETS: usize = 32;
/// Range of `speed` (monitor widths per second).
pub const SPEED_RANGE: (f32, f32) = (0.01, 2.0);
/// Range of `amplitude` (fractions of the monitor height).
pub const AMPLITUDE_RANGE: (f32, f32) = (0.0, 0.5);
/// Range of `silence_timeout` in seconds (3–5 s look best).
pub const SILENCE_TIMEOUT_RANGE: (f32, f32) = (1.0, 30.0);
/// Range of `thickness` (pixels at 100 % scaling).
pub const THICKNESS_RANGE: (f32, f32) = (0.5, 20.0);
/// Range of `dot_size` (pixels at 100 % scaling).
pub const DOT_SIZE_RANGE: (f32, f32) = (0.0, 40.0);
/// Range of `position` per axis (fractions of the monitor; outside 0–1 is off the monitor).
pub const POSITION_RANGE: (f32, f32) = (-0.5, 1.5);
/// Range of `font_size` of a lyrics widget (pixels at 100 % scaling).
pub const FONT_SIZE_RANGE: (f32, f32) = (8.0, 160.0);
/// Range of `max_width` of a lyrics widget (fractions of the monitor width).
pub const MAX_WIDTH_RANGE: (f32, f32) = (0.1, 1.0);
/// The font of a lyrics widget without `font_family`.
pub const DEFAULT_LYRICS_FONT: &str = "Segoe UI";
/// Range of `refresh` of a status tile in seconds.
pub const REFRESH_RANGE: (f32, f32) = (5.0, 3600.0);
/// `refresh` of a status tile without the key (seconds), as on the homepage.
pub const DEFAULT_REFRESH: f32 = 15.0;
/// Range of `warn_at` and `critical_at` of a status tile (percent).
pub const LEVEL_RANGE: (f32, f32) = (1.0, 100.0);
/// `warn_at` without the key: bars turn yellow from 85 % on.
pub const DEFAULT_WARN_AT: f32 = 85.0;
/// `critical_at` without the key: bars turn red from 95 % on.
pub const DEFAULT_CRITICAL_AT: f32 = 95.0;
/// Range of `scale` of a status tile.
pub const TILE_SCALE_RANGE: (f32, f32) = (0.5, 3.0);
/// The text of a status tile without `color`: the light text of the homepage's info bar
/// (`#e2e8f0`, Tailwind slate-200). Tags, bars and rules are lighter shades of it.
pub const TILE_COLOR: Color = Color::rgba(0xe2, 0xe8, 0xf0, 0xff);

/// What a widget shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum WidgetKind {
    /// A heart monitor trace driven by the system audio: a dot draws a line that jumps with the
    /// beat and travels away in `direction`; it goes flat in silence and stops after
    /// `silence_timeout`.
    #[default]
    AudioTrace,
    /// The current line of the playing song (Windows media session), built up word by word as
    /// it is sung, with the synchronized lyrics of a local `.lrc` file, the cache or LRCLIB.
    /// Hidden while nothing plays.
    Lyrics,
    /// Status tile of a Kubernetes cluster: CPU and memory of all nodes (metrics API), nodes
    /// that are not ready, and the free space of Longhorn (`longhorn`).
    Kubernetes,
    /// Status tile of a host running Glances (API v4): CPU, memory and its disks.
    Glances,
    /// Status tile of crontab-ui (`/api/upcoming`): three jobs, those that failed or were missed
    /// first (in red), then the next ones.
    CrontabUi,
    /// Status tile of backup-ui (`/api/summary`): jobs on schedule, overdue jobs or the last
    /// success, the fullest target and warnings.
    BackupUi,
    /// Status tile of Gatus (`/api/v1/endpoints/statuses`): endpoints up, the names of those
    /// down or the mean response time.
    Gatus,
    /// Status tile of Argo CD (`/api/v1/applications`): applications synced and healthy.
    #[serde(rename = "argocd")]
    ArgoCd,
    /// Status tile of Komodo (`GetStacksSummary`): stacks running, unhealthy and stopped.
    Komodo,
}

impl WidgetKind {
    /// The name used in the configuration (`"audio-trace"`, `"lyrics"`, `"glances"`, …).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AudioTrace => "audio-trace",
            Self::Lyrics => "lyrics",
            Self::Kubernetes => "kubernetes",
            Self::Glances => "glances",
            Self::CrontabUi => "crontab-ui",
            Self::BackupUi => "backup-ui",
            Self::Gatus => "gatus",
            Self::ArgoCd => "argocd",
            Self::Komodo => "komodo",
        }
    }

    /// Every kind, for lists in user interfaces.
    pub const ALL: [Self; 9] = [
        Self::AudioTrace,
        Self::Lyrics,
        Self::Kubernetes,
        Self::Glances,
        Self::CrontabUi,
        Self::BackupUi,
        Self::Gatus,
        Self::ArgoCd,
        Self::Komodo,
    ];

    /// The status tiles, in the order of the homepage's info bar.
    pub const TILES: [Self; 7] =
        [Self::Kubernetes, Self::Glances, Self::CrontabUi, Self::BackupUi, Self::Gatus, Self::ArgoCd, Self::Komodo];

    /// Whether this is a status tile (fetched by the homelab source and drawn as a tile).
    #[must_use]
    pub const fn is_tile(self) -> bool {
        !matches!(self, Self::AudioTrace | Self::Lyrics)
    }

    /// The name a status tile shows without `name` (`None`: the host of its `url`).
    #[must_use]
    pub const fn tile_title(self) -> Option<&'static str> {
        match self {
            Self::CrontabUi => Some("Crontab"),
            Self::BackupUi => Some("Backups"),
            Self::Gatus => Some("Gatus"),
            Self::ArgoCd => Some("Argo CD"),
            Self::Komodo => Some("Komodo"),
            Self::AudioTrace | Self::Lyrics | Self::Kubernetes | Self::Glances => None,
        }
    }

    /// Whether a click on a tile of this kind opens its `url` without `link` (the web
    /// interfaces; the APIs of Kubernetes and Glances are no page to open).
    #[must_use]
    pub const fn links_to_url(self) -> bool {
        matches!(self, Self::CrontabUi | Self::BackupUi | Self::Gatus | Self::ArgoCd | Self::Komodo)
    }

    /// Where a widget of this kind sits without `position`: the dot of a trace right of the
    /// centre, lyrics centred in the lower part of the monitor, a status tile near the top left
    /// corner.
    #[must_use]
    pub const fn default_position(self) -> [f32; 2] {
        match self {
            Self::AudioTrace => [0.75, 0.5],
            Self::Lyrics => [0.5, 0.82],
            // Below a bar at the top, in the left part.
            _ => [0.02, 0.05],
        }
    }

    /// The colour of a widget of this kind without `color`: a heart monitor green for a trace,
    /// white for lyrics, the info bar's light text for a status tile.
    #[must_use]
    pub const fn default_color(self) -> Color {
        match self {
            Self::AudioTrace => TRACE_COLOR,
            Self::Lyrics => LYRICS_COLOR,
            _ => TILE_COLOR,
        }
    }
}

/// How the lines of a lyrics widget sit at its `position`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum TextAlign {
    /// The lines start at the position.
    Left,
    /// The lines are centred on the position.
    #[default]
    Center,
    /// The lines end at the position.
    Right,
}

impl TextAlign {
    /// The name used in the configuration (`"left"`, `"center"`, `"right"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Center => "center",
            Self::Right => "right",
        }
    }

    /// Every alignment, for lists in user interfaces.
    pub const ALL: [Self; 3] = [Self::Left, Self::Center, Self::Right];
}

/// What the last word of every line of a lyrics widget does once it has been sung.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum LastWord {
    /// It stays in the line.
    #[default]
    Stay,
    /// It breaks off the line, tips over and falls away.
    BreakOff,
}

impl LastWord {
    /// The name used in the configuration (`"stay"`, `"break-off"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Stay => "stay",
            Self::BreakOff => "break-off",
        }
    }
}

/// Where the line of an audio trace travels: `"left"`, `"right"`, `"up"`, `"down"` or an angle
/// in degrees (counterclockwise from "right": 0 = right, 90 = up, 180 = left, 270 = down).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum TraceDirection {
    /// To the left (180°).
    #[default]
    Left,
    /// To the right (0°).
    Right,
    /// Upwards (90°).
    Up,
    /// Downwards (270°).
    Down,
    /// An angle in degrees, counterclockwise from "right".
    Degrees(f32),
}

impl TraceDirection {
    /// The angle in degrees (counterclockwise from "right", `0..360`; a non-finite angle counts
    /// as "left").
    #[must_use]
    pub fn degrees(self) -> f32 {
        match self {
            Self::Right => 0.0,
            Self::Up => 90.0,
            Self::Left => 180.0,
            Self::Down => 270.0,
            Self::Degrees(d) if d.is_finite() => d.rem_euclid(360.0),
            Self::Degrees(_) => 180.0,
        }
    }

    /// The unit vector of the travel direction in screen coordinates (`x` right, `y` down).
    #[must_use]
    pub fn vector(self) -> [f32; 2] {
        match self {
            // Exact values for the named directions.
            Self::Right => [1.0, 0.0],
            Self::Up => [0.0, -1.0],
            Self::Left => [-1.0, 0.0],
            Self::Down => [0.0, 1.0],
            Self::Degrees(_) => {
                let r = self.degrees().to_radians();
                [r.cos(), -r.sin()]
            }
        }
    }

    /// The name for the four named directions.
    #[must_use]
    pub const fn name(self) -> Option<&'static str> {
        match self {
            Self::Left => Some("left"),
            Self::Right => Some("right"),
            Self::Up => Some("up"),
            Self::Down => Some("down"),
            Self::Degrees(_) => None,
        }
    }
}

impl Serialize for TraceDirection {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Degrees(d) => serializer.serialize_f64(f64::from(*d)),
            named => serializer.serialize_str(named.name().unwrap_or("left")),
        }
    }
}

impl<'de> Deserialize<'de> for TraceDirection {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;

        impl serde::de::Visitor<'_> for Visitor {
            type Value = TraceDirection;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("\"left\", \"right\", \"up\", \"down\" or an angle in degrees")
            }

            fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<TraceDirection, E> {
                if v.is_finite() {
                    Ok(TraceDirection::Degrees(v as f32))
                } else {
                    Err(E::custom("the direction must be a finite angle"))
                }
            }

            fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<TraceDirection, E> {
                self.visit_f64(v as f64)
            }

            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<TraceDirection, E> {
                self.visit_f64(v as f64)
            }

            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<TraceDirection, E> {
                match v.trim().to_ascii_lowercase().as_str() {
                    "left" => Ok(TraceDirection::Left),
                    "right" => Ok(TraceDirection::Right),
                    "up" => Ok(TraceDirection::Up),
                    "down" => Ok(TraceDirection::Down),
                    _ => Err(E::custom(format!(
                        "unknown direction \"{v}\" (expected \"left\", \"right\", \"up\", \"down\" or an angle in degrees)"
                    ))),
                }
            }
        }

        deserializer.deserialize_any(Visitor)
    }
}

impl JsonSchema for TraceDirection {
    fn schema_name() -> Cow<'static, str> {
        "TraceDirection".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "description": "Where the line travels: \"left\", \"right\", \"up\", \"down\" or an angle in degrees (counterclockwise from right: 0 = right, 90 = up)",
            "anyOf": [
                { "description": "To the left.", "const": "left" },
                { "description": "To the right.", "const": "right" },
                { "description": "Upwards.", "const": "up" },
                { "description": "Downwards.", "const": "down" },
                { "description": "An angle in degrees, counterclockwise from right.", "type": "number" }
            ]
        })
    }
}

/// What moves the dot of an audio trace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum TraceMode {
    /// Every beat (detected onset) makes a heart beat pulse: a small dip, a tall spike, an
    /// overshoot and back; louder beats make taller spikes.
    #[default]
    Beat,
    /// The dot follows the smoothed loudness (of `band`).
    Level,
}

/// Which part of the spectrum drives an audio trace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum TraceBand {
    /// The whole spectrum: the overall loudness, and the beat detection of the audio analysis.
    #[default]
    All,
    /// The bass (40–260 Hz): kick drums and bass notes.
    Bass,
    /// The mids (260 Hz–3.6 kHz): voices, snare drums and most instruments.
    Mid,
    /// The treble (3.6–16 kHz): hi-hats and cymbals.
    Treble,
}

impl TraceBand {
    /// The name used in the configuration (`"all"`, `"bass"`, `"mid"`, `"treble"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Bass => "bass",
            Self::Mid => "mid",
            Self::Treble => "treble",
        }
    }

    /// Every band, for lists in user interfaces.
    pub const ALL: [Self; 4] = [Self::All, Self::Bass, Self::Mid, Self::Treble];
}

/// What the dot of an audio trace does after `silence_timeout`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum DotAfterSilence {
    /// It stays where it is.
    #[default]
    Keep,
    /// It fades out within a second.
    Fade,
    /// It disappears at once.
    Hide,
}

/// Which point of a status tile sits at its `position`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum TileAnchor {
    /// The top left corner.
    #[default]
    TopLeft,
    /// The middle of the top edge.
    Top,
    /// The top right corner.
    TopRight,
    /// The middle of the left edge.
    Left,
    /// The centre.
    Center,
    /// The middle of the right edge.
    Right,
    /// The bottom left corner.
    BottomLeft,
    /// The middle of the bottom edge.
    Bottom,
    /// The bottom right corner.
    BottomRight,
}

impl TileAnchor {
    /// Every anchor, for lists in user interfaces.
    pub const ALL: [Self; 9] = [
        Self::TopLeft,
        Self::Top,
        Self::TopRight,
        Self::Left,
        Self::Center,
        Self::Right,
        Self::BottomLeft,
        Self::Bottom,
        Self::BottomRight,
    ];

    /// The name used in the configuration (`"top-left"`, …).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::TopLeft => "top-left",
            Self::Top => "top",
            Self::TopRight => "top-right",
            Self::Left => "left",
            Self::Center => "center",
            Self::Right => "right",
            Self::BottomLeft => "bottom-left",
            Self::Bottom => "bottom",
            Self::BottomRight => "bottom-right",
        }
    }

    /// The anchor as fractions of the tile's width and height (`[0, 0]` top left).
    #[must_use]
    pub const fn fraction(self) -> [f32; 2] {
        match self {
            Self::TopLeft => [0.0, 0.0],
            Self::Top => [0.5, 0.0],
            Self::TopRight => [1.0, 0.0],
            Self::Left => [0.0, 0.5],
            Self::Center => [0.5, 0.5],
            Self::Right => [1.0, 0.5],
            Self::BottomLeft => [0.0, 1.0],
            Self::Bottom => [0.5, 1.0],
            Self::BottomRight => [1.0, 1.0],
        }
    }
}

/// The language of the labels of a status tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum TileLanguage {
    /// German when Windows shows German, English otherwise.
    #[default]
    Auto,
    /// German ("frei", "im Plan", "Fehler").
    De,
    /// English ("free", "on schedule", "Error").
    En,
}

impl TileLanguage {
    /// Every language, for lists in user interfaces.
    pub const ALL: [Self; 3] = [Self::Auto, Self::De, Self::En];

    /// The name used in the configuration.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::De => "de",
            Self::En => "en",
        }
    }
}

fn is_default_refresh(v: &f32) -> bool {
    *v == DEFAULT_REFRESH
}
fn is_default_warn_at(v: &f32) -> bool {
    *v == DEFAULT_WARN_AT
}
fn is_default_critical_at(v: &f32) -> bool {
    *v == DEFAULT_CRITICAL_AT
}
fn is_one(v: &f32) -> bool {
    *v == 1.0
}
fn is_true(v: &bool) -> bool {
    *v
}
fn is_default<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

/// One widget on the wallpaper, `[[wallpaper.widgets]]`.
///
/// Widgets are drawn over the wallpaper (over the image layers of a scene) at the monitor's full
/// resolution. They pause with the wallpaper and never keep it from pausing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct WallpaperWidget {
    /// What the widget shows.
    pub kind: WidgetKind,
    /// A name for the status and the settings app (optional).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// Show the widget.
    pub enabled: bool,
    /// The monitors that show the widget: indices, `"primary"` or names (like `bar.monitors`);
    /// empty = every monitor. In span mode it is drawn in the area of each listed monitor.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub monitors: Vec<BarMonitor>,
    /// Where the widget sits, `[x, y]` as fractions of the monitor (`[0.5, 0.5]` is the
    /// centre). `audio-trace`: the dot (default `[0.75, 0.5]`, right of the centre). `lyrics`:
    /// the anchor of the text: the vertical centre of its lines and, per `align`, where they
    /// start, their centre or where they end (default `[0.5, 0.82]`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<[f32; 2]>,
    /// `audio-trace`: where the line travels: `"left"`, `"right"`, `"up"`, `"down"` or an angle in
    /// degrees (counterclockwise from right).
    pub direction: TraceDirection,
    /// `audio-trace`: how fast the line travels, in monitor widths per second (0.01–2.0; 0.2
    /// crosses the whole width in 5 seconds).
    pub speed: f32,
    /// `audio-trace`: the largest displacement of the dot, as a fraction of the monitor height
    /// (0.0–0.5).
    pub amplitude: f32,
    /// `audio-trace`: what moves the dot: `"beat"` (a heart beat pulse per beat) or `"level"`
    /// (the loudness).
    pub mode: TraceMode,
    /// `audio-trace`: which part of the spectrum drives the line: `"all"` (the overall loudness
    /// and the beat detection of the audio analysis), `"bass"`, `"mid"` or `"treble"` (that
    /// band's level; in `"beat"` mode every clear rise of the band is a beat, so `"bass"` pulses
    /// on kick drums, `"treble"` on hi-hats; for the treble a `sensitivity` of 0.7-0.8 is
    /// recommended).
    pub band: TraceBand,
    /// `audio-trace`: 0.0–1.0. Higher values react to weaker beats and make the pulses (or the
    /// level) taller.
    pub sensitivity: f32,
    /// `audio-trace`: a small unrest of the line with the loudness between beats (0.0–1.0; 0 =
    /// perfectly flat between beats).
    pub jitter: f32,
    /// `audio-trace`: extra smoothing of the level that the `"level"` mode and the jitter follow
    /// (0.0–1.0; 0 = none, 1 = a time constant of half a second). Beats are not delayed.
    pub smoothing: f32,
    /// `audio-trace`: loudness below which it counts as silence (0.0–1.0 over -60–0 dBFS; 0.08
    /// is about -55 dBFS).
    pub silence_threshold: f32,
    /// `audio-trace`: seconds of silence after which no new line is drawn; the rest of the line
    /// travels out (1–30; 3–5 look best).
    pub silence_timeout: f32,
    /// Colour (with alpha). `audio-trace`: of the line and the dot (default a heart monitor
    /// green, `#3dff8b`). `lyrics`: of the text (default white). Status tiles: of the text and
    /// the icons; tags, bars and rules are lighter shades of it (default `#e2e8f0`; a dark one
    /// such as `#1e293b` suits a bright wallpaper). A tile has no card behind it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
    /// `audio-trace`: width of the line in pixels at 100 % scaling (0.5–20).
    pub thickness: f32,
    /// `audio-trace`: strength of the glow around the line (0.0–1.0; 0 = none).
    pub glow: f32,
    /// `audio-trace`: diameter of the dot in pixels at 100 % scaling (0–40; 0 = no dot).
    pub dot_size: f32,
    /// `audio-trace`: what the dot does after `silence_timeout`: `"keep"`, `"fade"` or `"hide"`.
    pub dot_after_silence: DotAfterSilence,
    /// Opacity of the whole widget (0.0–1.0).
    pub opacity: f32,
    /// `lyrics`: the font (a font family installed on the PC; empty = Segoe UI).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub font_family: String,
    /// `lyrics`: the font size in pixels at 100 % scaling (8–160).
    pub font_size: f32,
    /// `lyrics`: how the lines sit at `position`: `"left"` (they start there), `"center"` or
    /// `"right"` (they end there).
    pub align: TextAlign,
    /// `lyrics`: the widest a line may be, as a fraction of the monitor width (0.1–1.0). A
    /// longer line wraps onto a second line; one that does not fit on two lines is drawn
    /// smaller.
    pub max_width: f32,
    /// `lyrics`: a soft dark shadow behind the text, so that it stays readable on bright
    /// wallpapers.
    pub shadow: bool,
    /// `lyrics`: what the last word of every line does once it has been sung: `"stay"` or
    /// `"break-off"` (it breaks off the line, tips over and falls away while the rest of the
    /// line stays; a line of one word stays whole).
    pub last_word: LastWord,
    /// `lyrics`: shifts the lyrics in time, in milliseconds (-10000–10000). Positive values show
    /// every word later, negative values earlier (for players whose reported position is ahead
    /// of or behind what you hear).
    #[schemars(range(min = -10000, max = 10000))]
    pub offset_ms: i32,
    /// `lyrics`: look lyrics up on LRCLIB (lrclib.net) when no local file and no cached copy
    /// has them. Sends the title, artist, album and length of the playing track to lrclib.net.
    pub online: bool,
    /// `lyrics`: a folder with `.lrc` files named `Artist - Title.lrc` or `Title.lrc`; they win
    /// over the cache and LRCLIB (empty = none).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub lyrics_dir: String,
    /// `lyrics`: `"word"` builds the line up word by word as it is sung, `"line"` shows each
    /// line whole from its start.
    pub reveal: LyricsReveal,
    /// `lyrics`: what it shows while a track has no synchronized lyrics, while they are looked
    /// up and when they cannot be fetched: `"title"` (artist and title, dimmed) or `"hide"`
    /// (nothing).
    pub fallback: LyricsFallback,
    /// Status tiles: the address of the system, `http://` or `https://` with host and optional
    /// port and path (`kubernetes`: the API server; `glances`: the web server, for example
    /// `http://host:61208`; the others: the address of their web interface or API).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub url: String,
    /// Status tiles: the page a click on the tile opens (`http://` or `https://`; `""` = none).
    /// Without the key, `crontab-ui`, `backup-ui`, `gatus`, `argocd` and `komodo` open their `url`;
    /// `kubernetes` and `glances` open nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// Status tiles: a token sent as `Authorization: Bearer` (`kubernetes`, `argocd`, `gatus`; any
    /// tile behind a proxy that takes one), as `"vault:<mount>/<path>#<FIELD>"`,
    /// `"credman:<name>"` (a name `apps/<path>/<FIELD>` counts as
    /// `"vault:apps/<path>#<FIELD>"`) or `"env:<NAME>"`, never the token itself. Without the key,
    /// `argocd`, `gatus` and `kubernetes` read their standard entry of the Windows Credential
    /// Manager (`apps/server/argocd/api-tessera/TOKEN`, `apps/server/gatus/api-tessera/TOKEN`,
    /// `apps/server/<name>/api-tessera/TOKEN`; `<name>` is the `name`, else the first part of the
    /// host of `url`, none for an IP address).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<SecretRef>,
    /// Status tiles: the user name of HTTP basic authentication (with `password`). Empty,
    /// `backup-ui` and `crontab-ui` read it from their standard entry
    /// (`apps/server/<kind>/api-tessera/USERNAME`).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub username: String,
    /// Status tiles: the password of HTTP basic authentication (with `username`), as
    /// `"vault:<mount>/<path>#<FIELD>"`, `"credman:<name>"` (a name `apps/<path>/<FIELD>` counts
    /// as `"vault:apps/<path>#<FIELD>"`) or `"env:<NAME>"`. Without the key,
    /// `backup-ui` and `crontab-ui` read their standard entry
    /// (`apps/server/<kind>/api-tessera/PASSWORD`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub password: Option<SecretRef>,
    /// `komodo`: the API key (`X-Api-Key`), as `"vault:<mount>/<path>#<FIELD>"`,
    /// `"credman:<name>"` (a name `apps/<path>/<FIELD>` counts as `"vault:apps/<path>#<FIELD>"`)
    /// or `"env:<NAME>"`. Without the key, the standard entry
    /// `apps/server/komodo/api-tessera/API_KEY`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_key: Option<SecretRef>,
    /// `komodo`: the API secret (`X-Api-Secret`), as `"vault:<mount>/<path>#<FIELD>"`,
    /// `"credman:<name>"` (a name `apps/<path>/<FIELD>` counts as `"vault:apps/<path>#<FIELD>"`)
    /// or `"env:<NAME>"`. Without the key, the standard entry
    /// `apps/server/komodo/api-tessera/API_SECRET`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_secret: Option<SecretRef>,
    /// Status tiles: seconds between two fetches (5–3600).
    #[serde(skip_serializing_if = "is_default_refresh")]
    pub refresh: f32,
    /// Status tiles: from this load in percent on, bars and values turn yellow (1–100).
    #[serde(skip_serializing_if = "is_default_warn_at")]
    pub warn_at: f32,
    /// Status tiles: from this load in percent on, bars and values turn red (1–100).
    #[serde(skip_serializing_if = "is_default_critical_at")]
    pub critical_at: f32,
    /// Status tiles: which point of the tile sits at `position`: `"top-left"`, `"top"`,
    /// `"top-right"`, `"left"`, `"center"`, `"right"`, `"bottom-left"`, `"bottom"` or
    /// `"bottom-right"`.
    #[serde(skip_serializing_if = "is_default")]
    pub anchor: TileAnchor,
    /// Status tiles: the size of the tile, on top of the monitor's scaling (0.5–3.0).
    #[serde(skip_serializing_if = "is_one")]
    pub scale: f32,
    /// Status tiles: the language of the labels: `"auto"` (German when Windows shows German),
    /// `"de"` or `"en"`.
    #[serde(skip_serializing_if = "is_default")]
    pub language: TileLanguage,
    /// `kubernetes`: show the free space of Longhorn on the right (read from the Longhorn nodes
    /// of the cluster, `nodes.longhorn.io` in `longhorn-system`).
    #[serde(skip_serializing_if = "is_true")]
    pub longhorn: bool,
    /// `glances`: the mount points to show, in this order (empty = every real disk of at least
    /// 1 GiB, without bind mounts; a `/rootfs` prefix is removed).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub mounts: Vec<String>,
}

/// The default colour of an audio trace (a heart monitor green).
pub const TRACE_COLOR: Color = Color::rgb(0x3d, 0xff, 0x8b);
/// The default colour of lyrics (white).
pub const LYRICS_COLOR: Color = Color::rgb(0xff, 0xff, 0xff);

impl Default for WallpaperWidget {
    fn default() -> Self {
        Self {
            kind: WidgetKind::AudioTrace,
            name: String::new(),
            enabled: true,
            monitors: Vec::new(),
            position: None,
            direction: TraceDirection::Left,
            speed: 0.2,
            amplitude: 0.12,
            mode: TraceMode::Beat,
            band: TraceBand::All,
            sensitivity: 0.5,
            jitter: 0.1,
            smoothing: 0.0,
            silence_threshold: 0.08,
            silence_timeout: 4.0,
            color: None,
            thickness: 2.5,
            glow: 0.6,
            dot_size: 8.0,
            dot_after_silence: DotAfterSilence::Keep,
            opacity: 1.0,
            font_family: String::new(),
            font_size: 32.0,
            align: TextAlign::Center,
            max_width: 0.6,
            shadow: true,
            last_word: LastWord::Stay,
            offset_ms: 0,
            online: true,
            lyrics_dir: String::new(),
            reveal: LyricsReveal::Word,
            fallback: LyricsFallback::Title,
            url: String::new(),
            link: None,
            token: None,
            username: String::new(),
            password: None,
            api_key: None,
            api_secret: None,
            refresh: DEFAULT_REFRESH,
            warn_at: DEFAULT_WARN_AT,
            critical_at: DEFAULT_CRITICAL_AT,
            anchor: TileAnchor::TopLeft,
            scale: 1.0,
            language: TileLanguage::Auto,
            longhorn: true,
            mounts: Vec::new(),
        }
    }
}

impl WallpaperWidget {
    /// Whether the monitor described by `facts` shows this widget (every monitor without a
    /// `monitors` list).
    #[must_use]
    pub fn shown_on(&self, facts: &MonitorFacts<'_>) -> bool {
        self.monitors.is_empty() || self.monitors.iter().any(|m| m.matches(facts))
    }

    /// The name for messages: `name`, or the kind and the position in the list.
    #[must_use]
    pub fn label(&self, index: usize) -> String {
        if self.name.trim().is_empty() {
            format!("{} #{}", self.kind.as_str(), index + 1)
        } else {
            self.name.trim().to_owned()
        }
    }

    /// Whether the widget reacts to the system audio (audio capture must run while it is
    /// visible).
    #[must_use]
    pub const fn uses_audio(&self) -> bool {
        matches!(self.kind, WidgetKind::AudioTrace)
    }

    /// Whether the widget shows lyrics (the lyrics source must run while it is visible).
    #[must_use]
    pub const fn uses_lyrics(&self) -> bool {
        matches!(self.kind, WidgetKind::Lyrics)
    }

    /// Whether the widget is a status tile (the homelab source must run while it is visible).
    #[must_use]
    pub const fn is_tile(&self) -> bool {
        self.kind.is_tile()
    }

    /// The name a status tile shows: `name`, else the title of its kind, else the first part of
    /// the host of its `url` (`vm-docker-01` of `http://vm-docker-01.example.internal:61208`).
    #[must_use]
    pub fn tile_name(&self) -> String {
        let name = self.name.trim();
        if !name.is_empty() {
            return name.to_owned();
        }
        if let Some(title) = self.kind.tile_title() {
            return title.to_owned();
        }
        let host = url_host(&self.url);
        let first = host.split('.').next().unwrap_or_default();
        // An address (an IP) is shown whole.
        if host.parse::<std::net::IpAddr>().is_ok() || host.starts_with('[') {
            host.to_owned()
        } else if first.is_empty() {
            self.kind.as_str().to_owned()
        } else {
            first.to_owned()
        }
    }

    /// The page a click on this status tile opens (`None`: none): `link`, else the `url` of the
    /// kinds with a web interface ([`WidgetKind::links_to_url`]). Only `http`/`https` addresses
    /// without credentials in them.
    #[must_use]
    pub fn tile_link(&self) -> Option<String> {
        let link = match &self.link {
            Some(l) => l.trim(),
            None if self.kind.links_to_url() => self.url.trim(),
            None => "",
        };
        WebTarget::of(link).is_some().then(|| link.to_owned())
    }

    /// `position`, or the default of the kind.
    #[must_use]
    pub fn position(&self) -> [f32; 2] {
        self.position.unwrap_or(self.kind.default_position())
    }

    /// `color`, or the default of the kind.
    #[must_use]
    pub fn color(&self) -> Color {
        self.color.unwrap_or(self.kind.default_color())
    }

    /// `font_family` trimmed, or [`DEFAULT_LYRICS_FONT`].
    #[must_use]
    pub fn font(&self) -> &str {
        match self.font_family.trim() {
            "" => DEFAULT_LYRICS_FONT,
            f => f,
        }
    }

    /// The keys this widget sets (to other values than their defaults) although its kind does
    /// not read them.
    #[must_use]
    pub fn unused_keys(&self) -> Vec<&'static str> {
        let d = Self::default();
        let trace = [
            ("direction", self.direction != d.direction),
            ("speed", self.speed != d.speed),
            ("amplitude", self.amplitude != d.amplitude),
            ("mode", self.mode != d.mode),
            ("band", self.band != d.band),
            ("sensitivity", self.sensitivity != d.sensitivity),
            ("jitter", self.jitter != d.jitter),
            ("smoothing", self.smoothing != d.smoothing),
            ("silence_threshold", self.silence_threshold != d.silence_threshold),
            ("silence_timeout", self.silence_timeout != d.silence_timeout),
            ("thickness", self.thickness != d.thickness),
            ("glow", self.glow != d.glow),
            ("dot_size", self.dot_size != d.dot_size),
            ("dot_after_silence", self.dot_after_silence != d.dot_after_silence),
        ];
        let lyrics = [
            ("font_family", self.font_family != d.font_family),
            ("font_size", self.font_size != d.font_size),
            ("align", self.align != d.align),
            ("max_width", self.max_width != d.max_width),
            ("shadow", self.shadow != d.shadow),
            ("last_word", self.last_word != d.last_word),
            ("offset_ms", self.offset_ms != d.offset_ms),
            ("online", self.online != d.online),
            ("lyrics_dir", self.lyrics_dir != d.lyrics_dir),
            ("reveal", self.reveal != d.reveal),
            ("fallback", self.fallback != d.fallback),
        ];
        let tile = [
            ("url", self.url != d.url),
            ("link", self.link != d.link),
            ("token", self.token != d.token),
            ("username", self.username != d.username),
            ("password", self.password != d.password),
            ("refresh", self.refresh != d.refresh),
            ("warn_at", self.warn_at != d.warn_at),
            ("critical_at", self.critical_at != d.critical_at),
            ("anchor", self.anchor != d.anchor),
            ("scale", self.scale != d.scale),
            ("language", self.language != d.language),
        ];
        let komodo = [("api_key", self.api_key != d.api_key), ("api_secret", self.api_secret != d.api_secret)];
        let kubernetes = [("longhorn", self.longhorn != d.longhorn)];
        let glances = [("mounts", self.mounts != d.mounts)];
        let mut unused = Vec::new();
        let mut add = |group: &[(&'static str, bool)], used: bool| {
            if !used {
                unused.extend(group.iter().filter(|(_, set)| *set).map(|(key, _)| *key));
            }
        };
        let k = self.kind;
        add(&trace, k == WidgetKind::AudioTrace);
        add(&lyrics, k == WidgetKind::Lyrics);
        add(&tile, k.is_tile());
        add(&komodo, k == WidgetKind::Komodo);
        add(&kubernetes, k == WidgetKind::Kubernetes);
        add(&glances, k == WidgetKind::Glances);
        unused
    }
}

/// The host of an `http(s)://` address (without port, user or path; `""` if there is none).
#[must_use]
pub fn url_host(url: &str) -> &str {
    let rest = url.trim();
    let rest = rest.split_once("://").map_or(rest, |(_, r)| r);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    if host.starts_with('[') {
        // An IPv6 address keeps its brackets.
        return host.split_once(']').map_or(host, |(h, _)| &host[..=h.len()]);
    }
    host.split(':').next().unwrap_or_default()
}

/// Whether the address carries credentials (`user:password@host`).
#[must_use]
pub fn has_userinfo(url: &str) -> bool {
    let rest = url.trim().split_once("://").map_or(url, |(_, r)| r);
    rest.split(['/', '?', '#']).next().is_some_and(|authority| authority.contains('@'))
}

/// Where a request to an `http://` or `https://` address goes: the address split for the
/// transport of the status tiles. The configuration check and the transport use the same split,
/// so an address the check accepts is one the tile can ask.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebTarget {
    /// `https`.
    pub secure: bool,
    /// The host name or IP address (an IPv6 address without its brackets).
    pub host: String,
    /// The port (the scheme's default if the address has none).
    pub port: u16,
    /// Path and query, starting with `/`.
    pub object: String,
}

impl WebTarget {
    /// Splits an `http://` or `https://` address; `None` for another scheme, no host, a port
    /// that is not 1–65535, credentials in the address (`user:password@`), a bare IPv6 address
    /// or white space.
    #[must_use]
    pub fn of(url: &str) -> Option<Self> {
        let url = url.trim();
        if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return None;
        }
        let (scheme, rest) = url.split_once("://")?;
        let secure = match scheme.to_ascii_lowercase().as_str() {
            "https" => true,
            "http" => false,
            _ => return None,
        };
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let (authority, tail) = rest.split_at(end);
        if authority.contains('@') {
            return None;
        }
        let (host, port) = if let Some(v6) = authority.strip_prefix('[') {
            let (host, after) = v6.split_once(']')?;
            if !after.is_empty() && !after.starts_with(':') {
                return None;
            }
            (host, after.strip_prefix(':'))
        } else {
            match authority.rsplit_once(':') {
                Some((h, p)) => (h, Some(p)),
                None => (authority, None),
            }
        };
        let port = match port {
            Some(p) => p.parse().ok().filter(|&p| p != 0)?,
            None if secure => 443,
            None => 80,
        };
        if host.is_empty() || host.contains(':') && !authority.starts_with('[') {
            return None;
        }
        let tail = tail.split('#').next().unwrap_or_default();
        let object = if tail.starts_with('/') { tail.to_owned() } else { format!("/{tail}") };
        Some(Self { secure, host: host.to_owned(), port, object })
    }
}

/// Whether `text` is an `http://` or `https://` address with a host.
#[must_use]
pub fn is_web_address(text: &str) -> bool {
    let lower = text.trim().to_ascii_lowercase();
    (lower.starts_with("http://") || lower.starts_with("https://"))
        && !url_host(text).is_empty()
        && !text.chars().any(|c| c.is_whitespace() || c.is_control())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WallpaperConfig;

    #[test]
    fn widgets_parse_with_defaults() {
        let cfg: WallpaperConfig = toml::from_str(
            "[[widgets]]\nkind = \"audio-trace\"\nmonitors = [0, \"primary\", \"DELL\"]\ndirection = \"up\"\n\
             [[widgets]]\nkind = \"audio-trace\"\ndirection = 45\nmode = \"level\"\ncolor = \"#ff0000\"\n\
             dot_after_silence = \"fade\"\n[[widgets]]\n",
        )
        .unwrap();
        assert_eq!(cfg.widgets.len(), 3);
        let w = &cfg.widgets[0];
        assert_eq!(w.monitors, [BarMonitor::Index(0), BarMonitor::Primary, BarMonitor::Name("DELL".into())]);
        assert_eq!(
            (w.direction, w.position(), w.speed, w.silence_timeout),
            (TraceDirection::Up, [0.75, 0.5], 0.2, 4.0)
        );
        assert!(w.enabled && w.uses_audio());
        let w = &cfg.widgets[1];
        assert_eq!((w.direction.degrees(), w.mode, w.color()), (45.0, TraceMode::Level, Color::rgb(255, 0, 0)));
        assert_eq!(w.dot_after_silence, DotAfterSilence::Fade);
        assert_eq!(cfg.widgets[2], WallpaperWidget::default(), "every field has a default");

        let err = toml::from_str::<WallpaperConfig>("[[widgets]]\nkind = \"clock\"\n").unwrap_err().to_string();
        assert!(err.contains("unknown variant `clock`"), "{err}");
        let err = toml::from_str::<WallpaperConfig>("[[widgets]]\nsped = 1\n").unwrap_err().to_string();
        assert!(err.contains("unknown field `sped`"), "{err}");
        let err = toml::from_str::<WallpaperConfig>("[[widgets]]\ndirection = \"north\"\n").unwrap_err().to_string();
        assert!(err.contains("unknown direction \"north\""), "{err}");
    }

    #[test]
    fn lyrics_widgets_parse_with_their_own_defaults() {
        let cfg: WallpaperConfig = toml::from_str(
            "[[widgets]]\nkind = \"lyrics\"\n\
             [[widgets]]\nkind = \"lyrics\"\nposition = [0.1, 0.9]\ncolor = \"#ff000080\"\nfont_family = \" Bahnschrift \"\n\
             font_size = 48\nalign = \"left\"\nmax_width = 0.4\nshadow = false\nlast_word = \"break-off\"\n\
             offset_ms = -250\nonline = false\n\
             lyrics_dir = 'D:\\Lyrics'\nreveal = \"line\"\nfallback = \"hide\"\n",
        )
        .unwrap();
        let w = &cfg.widgets[0];
        assert_eq!(
            (w.kind, w.position(), w.color(), w.font()),
            (WidgetKind::Lyrics, [0.5, 0.82], LYRICS_COLOR, "Segoe UI")
        );
        assert_eq!((w.font_size, w.align, w.max_width, w.shadow), (32.0, TextAlign::Center, 0.6, true));
        assert_eq!((w.offset_ms, w.online, w.lyrics_dir.as_str()), (0, true, ""));
        assert_eq!((w.reveal, w.fallback, w.last_word), (LyricsReveal::Word, LyricsFallback::Title, LastWord::Stay));
        assert!(w.uses_lyrics() && !w.uses_audio() && w.unused_keys().is_empty());
        let w = &cfg.widgets[1];
        assert_eq!((w.position(), w.color(), w.font()), ([0.1, 0.9], Color::rgba(255, 0, 0, 0x80), "Bahnschrift"));
        assert_eq!((w.font_size, w.align, w.max_width, w.shadow), (48.0, TextAlign::Left, 0.4, false));
        assert_eq!((w.offset_ms, w.online, w.lyrics_dir.as_str()), (-250, false, "D:\\Lyrics"));
        assert_eq!((w.reveal, w.fallback, w.last_word), (LyricsReveal::Line, LyricsFallback::Hide, LastWord::BreakOff));
        // Unset position and colour are not written; the kind's defaults apply when read.
        let text = toml::to_string(&cfg.widgets[0]).unwrap();
        assert!(text.contains("kind = \"lyrics\"") && !text.contains("position") && !text.contains("color"), "{text}");
        assert_eq!(toml::from_str::<WallpaperWidget>(&text).unwrap(), cfg.widgets[0], "round trip");
        let err = toml::from_str::<WallpaperConfig>("[[widgets]]\nkind = \"lyrics\"\nalign = \"justify\"\n")
            .unwrap_err()
            .to_string();
        assert!(err.contains("unknown variant `justify`"), "{err}");
    }

    #[test]
    fn keys_of_the_other_kind_are_named() {
        let w = WallpaperWidget { kind: WidgetKind::Lyrics, speed: 1.0, glow: 0.0, ..WallpaperWidget::default() };
        assert_eq!(w.unused_keys(), ["speed", "glow"]);
        let w = WallpaperWidget {
            font_size: 50.0,
            shadow: false,
            last_word: LastWord::BreakOff,
            online: false,
            ..WallpaperWidget::default()
        };
        assert_eq!(w.unused_keys(), ["font_size", "shadow", "last_word", "online"]);
        assert!(WallpaperWidget::default().unused_keys().is_empty());
        // Shared keys belong to every kind.
        let w = WallpaperWidget {
            position: Some([0.2, 0.2]),
            color: Some(Color::rgb(1, 2, 3)),
            ..WallpaperWidget::default()
        };
        assert!(w.unused_keys().is_empty());
        assert_eq!(
            WidgetKind::ALL.map(WidgetKind::as_str),
            ["audio-trace", "lyrics", "kubernetes", "glances", "crontab-ui", "backup-ui", "gatus", "argocd", "komodo"]
        );
    }

    #[test]
    fn status_tiles_parse() {
        let cfg: WallpaperConfig = toml::from_str(
            "[[widgets]]\nkind = \"glances\"\nurl = \"http://vm-docker-01.example.internal:61208\"\n\
             [[widgets]]\nkind = \"argocd\"\nurl = \"https://argo.example.internal\"\ntoken = \"credman:tessera/argocd\"\n\
             anchor = \"top-right\"\nposition = [0.98, 0.05]\nrefresh = 30\nlanguage = \"de\"\n\
             [[widgets]]\nkind = \"komodo\"\nurl = \"https://komodo.example.internal\"\napi_key = \"env:KOMODO_KEY\"\n\
             api_secret = \"plain-secret\"\nlink = \"\"\n\
             [[widgets]]\nkind = \"kubernetes\"\nurl = \"https://10.0.0.5:6443\"\nlonghorn = false\nspeed = 1\n",
        )
        .unwrap();
        let w = &cfg.widgets[0];
        assert!(w.is_tile() && !w.uses_audio() && !w.uses_lyrics());
        assert_eq!((w.tile_name(), w.tile_link()), ("vm-docker-01".to_owned(), None));
        assert_eq!(
            (w.position(), w.color(), w.refresh, w.anchor),
            ([0.02, 0.05], TILE_COLOR, 15.0, TileAnchor::TopLeft)
        );
        let w = &cfg.widgets[1];
        assert_eq!(w.token, Some(SecretRef::CredMan("tessera/argocd".into())));
        assert_eq!(
            (w.tile_name(), w.tile_link()),
            ("Argo CD".to_owned(), Some("https://argo.example.internal".to_owned()))
        );
        assert_eq!((w.anchor.fraction(), w.refresh, w.language), ([1.0, 0.0], 30.0, TileLanguage::De));
        let w = &cfg.widgets[2];
        assert_eq!(w.api_key, Some(SecretRef::Env("KOMODO_KEY".into())));
        assert!(w.api_secret.as_ref().is_some_and(|s| s.error().is_some()), "a plaintext secret is not kept");
        assert_eq!(w.tile_link(), None, "link = \"\" opens nothing");
        let w = &cfg.widgets[3];
        assert_eq!((w.tile_name(), w.longhorn), ("10.0.0.5".to_owned(), false));
        assert_eq!(w.unused_keys(), ["speed"]);
        // Tile keys are unused elsewhere; kind specific keys on other tiles too.
        let w = WallpaperWidget { url: "http://x".into(), refresh: 20.0, ..WallpaperWidget::default() };
        assert_eq!(w.unused_keys(), ["url", "refresh"]);
        let w = WallpaperWidget {
            kind: WidgetKind::Gatus,
            longhorn: false,
            mounts: vec!["/".into()],
            ..WallpaperWidget::default()
        };
        assert_eq!(w.unused_keys(), ["longhorn", "mounts"]);
        // Unset tile keys are not written.
        let text = toml::to_string(&WallpaperWidget::default()).unwrap();
        assert!(!text.contains("refresh") && !text.contains("longhorn") && !text.contains("url"), "{text}");
        let text = toml::to_string(&cfg.widgets[1]).unwrap();
        assert_eq!(toml::from_str::<WallpaperWidget>(&text).unwrap(), cfg.widgets[1], "round trip");
    }

    #[test]
    fn hosts_of_addresses() {
        assert_eq!(url_host("https://user@argo.example.internal:8443/path?q"), "argo.example.internal");
        assert_eq!(url_host("http://[::1]:61208"), "[::1]");
        assert_eq!(url_host("host:80"), "host");
        assert!(is_web_address("HTTPS://a.example.internal"));
        assert!(!is_web_address("https://"));
        assert!(!is_web_address("file:///c:/x"));
        assert!(!is_web_address("https://a b"));
        assert_eq!(
            WallpaperWidget { url: "http://[::1]:1".into(), kind: WidgetKind::Glances, ..WallpaperWidget::default() }
                .tile_name(),
            "[::1]"
        );
    }

    #[test]
    fn directions() {
        let close = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6;
        assert!(close(TraceDirection::Left.vector(), TraceDirection::Degrees(180.0).vector()));
        assert!(close(TraceDirection::Up.vector(), TraceDirection::Degrees(90.0).vector()));
        assert!(close(TraceDirection::Down.vector(), TraceDirection::Degrees(-90.0).vector()));
        assert_eq!(TraceDirection::Degrees(-90.0).degrees(), 270.0);
        assert_eq!(TraceDirection::Degrees(f32::NAN).degrees(), 180.0);
        // Named directions are written as names, others as numbers.
        let w = WallpaperWidget { direction: TraceDirection::Degrees(30.0), ..WallpaperWidget::default() };
        let text = toml::to_string(&w).unwrap();
        assert!(text.contains("direction = 30.0"), "{text}");
        assert_eq!(toml::from_str::<WallpaperWidget>(&text).unwrap(), w, "round trip");
        let text = toml::to_string(&WallpaperWidget::default()).unwrap();
        assert!(text.contains("direction = \"left\"") && text.contains("kind = \"audio-trace\""), "{text}");
    }

    #[test]
    fn monitor_selection() {
        let facts = |index, primary, model| MonitorFacts { index, primary, model, alias: None, id: "id" };
        let all = WallpaperWidget::default();
        assert!(all.shown_on(&facts(3, false, "X")));
        let some = WallpaperWidget {
            monitors: vec![BarMonitor::Primary, BarMonitor::Name("dell".into())],
            ..WallpaperWidget::default()
        };
        assert!(some.shown_on(&facts(1, true, "LG")));
        assert!(some.shown_on(&facts(2, false, "DELL U2720Q")));
        assert!(!some.shown_on(&facts(0, false, "LG")));
        assert_eq!(some.label(1), "audio-trace #2");
        assert_eq!(WallpaperWidget { name: " Pulse ".into(), ..some }.label(1), "Pulse");
    }
}
