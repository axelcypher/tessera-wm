//! The line symbols of the settings window (design system "Latinum Glas"): outlines in the style
//! of [Lucide](https://lucide.dev) on a 24 × 24 grid, drawn with a stroke of 1.75 units, round ends
//! and corners, at 16 points ([`SIZE`]) or 14 points ([`SIZE_SMALL`]) in the colour of the text
//! around them.
//!
//! The shapes are Lucide's (ISC license, see `crates/settings/LICENSE-LUCIDE`), copied from the
//! SVG files of the npm package `lucide-static` (1.91.0) as path data. `<circle>`, `<rect>`, `<line>` and
//! `<polyline>` were written as paths when they were copied, so that one small parser
//! ([`parse`]) reads every symbol; it knows the path commands M, L, H, V, C, S, Q, T, A and Z,
//! absolute and relative. Curves and arcs become polylines once (cached per symbol) and are
//! drawn as epaint paths: no SVG renderer and no image textures, so the symbols are sharp at every
//! scale and take the colour of their widget.
//!
//! Only the settings window uses them; the bar keeps its icon fonts.

use std::sync::OnceLock;

use eframe::egui::{self, Color32, Pos2, Rect, Sense, Ui, Vec2, pos2, vec2};
use eframe::emath::GuiRounding as _;

use crate::validation::Severity;

/// The size of a symbol in points (buttons, tiles, the title bar).
pub(crate) const SIZE: f32 = 16.0;
/// The size of a small symbol (inside small buttons, next to secondary text).
pub(crate) const SIZE_SMALL: f32 = 14.0;
/// The width of the stroke on the 24-unit grid (Lucide draws with 2; "Latinum Glas" with 1.75).
pub(crate) const STROKE: f32 = 1.75;
/// The grid the path data is written on.
const VIEW_BOX: f32 = 24.0;
/// Curves are cut into straight pieces of about this length (grid units, 0.67 px at 16 points).
const FLATTEN_STEP: f32 = 1.0;

/// A symbol: one Lucide icon (its name in the comment).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Symbol {
    /// `mouse-pointer`
    MousePointer,
    /// `app-window`
    AppWindow,
    /// `picture-in-picture-2`
    PictureInPicture2,
    /// `move`
    Move,
    /// `layout-grid`
    LayoutGrid,
    /// `columns-2`
    Columns2,
    /// `repeat`
    Repeat,
    /// `gallery-horizontal`
    GalleryHorizontal,
    /// `sticky-note`
    StickyNote,
    /// `monitor`
    Monitor,
    /// `keyboard`
    Keyboard,
    /// `list-checks`
    ListChecks,
    /// `square-dashed`
    SquareDashed,
    /// `blend`
    Blend,
    /// `film`
    Film,
    /// `layers`
    Layers,
    /// `panel-top`
    PanelTop,
    /// `image`
    Image,
    /// `mountain`
    Mountain,
    /// `layout-dashboard`
    LayoutDashboard,
    /// `gauge`
    Gauge,
    /// `folder`
    Folder,
    /// `lightbulb`
    Lightbulb,
    /// `plug`
    Plug,
    /// `power`
    Power,
    /// `log-in`
    LogIn,
    /// `file-text`
    FileText,
    /// `save`
    Save,
    /// `bell`
    Bell,
    /// `settings`
    Settings,
    /// `lock`
    Lock,
    /// `ellipsis`
    Ellipsis,
    /// `palette`
    Palette,
    /// `search`
    Search,
    /// `chevron-down`
    ChevronDown,
    /// `chevron-right`
    ChevronRight,
    /// `arrow-left`
    ArrowLeft,
    /// `arrow-right`
    ArrowRight,
    /// `undo-2`
    Undo2,
    /// `redo-2`
    Redo2,
    /// `minus`
    Minus,
    /// `plus`
    Plus,
    /// `square`
    Square,
    /// `copy`
    Copy,
    /// `x`
    X,
    /// `info`
    Info,
    /// `triangle-alert`
    TriangleAlert,
    /// `octagon-x`
    OctagonX,
    /// `circle-check`
    CircleCheck,
    /// `circle`
    Circle,
    /// `play`
    Play,
    /// `refresh-cw`
    RefreshCw,
    /// `circle-dot`
    CircleDot,
    /// `grip-vertical`
    GripVertical,
}

impl Symbol {
    /// Every symbol, in the order of the declaration (the cache is indexed by it).
    pub(crate) const ALL: [Self; 54] = [
        Self::MousePointer,
        Self::AppWindow,
        Self::PictureInPicture2,
        Self::Move,
        Self::LayoutGrid,
        Self::Columns2,
        Self::Repeat,
        Self::GalleryHorizontal,
        Self::StickyNote,
        Self::Monitor,
        Self::Keyboard,
        Self::ListChecks,
        Self::SquareDashed,
        Self::Blend,
        Self::Film,
        Self::Layers,
        Self::PanelTop,
        Self::Image,
        Self::Mountain,
        Self::LayoutDashboard,
        Self::Gauge,
        Self::Folder,
        Self::Lightbulb,
        Self::Plug,
        Self::Power,
        Self::LogIn,
        Self::FileText,
        Self::Save,
        Self::Bell,
        Self::Settings,
        Self::Lock,
        Self::Ellipsis,
        Self::Palette,
        Self::Search,
        Self::ChevronDown,
        Self::ChevronRight,
        Self::ArrowLeft,
        Self::ArrowRight,
        Self::Undo2,
        Self::Redo2,
        Self::Minus,
        Self::Plus,
        Self::Square,
        Self::Copy,
        Self::X,
        Self::Info,
        Self::TriangleAlert,
        Self::OctagonX,
        Self::CircleCheck,
        Self::Circle,
        Self::Play,
        Self::RefreshCw,
        Self::CircleDot,
        Self::GripVertical,
    ];

    /// The path data of the symbol on the 24-unit grid, one string per SVG element.
    const fn paths(self) -> &'static [&'static str] {
        match self {
            Self::MousePointer => &[
                "M12.79 14.52a3 3 0 0 1 1.73-1.73l4.98-1.92a1 1 0 0 0-.13-1.8l-15-6a1 1 0 0 0-1.3 1.3l6 15a1 1 0 0 0 1.86-.01z",
                "M13.47 13.47 21 21",
            ],
            Self::AppWindow => &[
                "M4 4H20A2 2 0 0 1 22 6V18A2 2 0 0 1 20 20H4A2 2 0 0 1 2 18V6A2 2 0 0 1 4 4Z",
                "M14 4v4",
                "M18 4v4",
                "M2 8h20",
            ],
            Self::PictureInPicture2 => &[
                "M21 9V6a2 2 0 0 0-2-2H4a2 2 0 0 0-2 2v10c0 1.1.9 2 2 2h4",
                "M14 13H20A2 2 0 0 1 22 15V18A2 2 0 0 1 20 20H14A2 2 0 0 1 12 18V15A2 2 0 0 1 14 13Z",
            ],
            Self::Move => &["M12 2v20", "m15 19-3 3-3-3", "m19 9 3 3-3 3", "M2 12h20", "m5 9-3 3 3 3", "m9 5 3-3 3 3"],
            Self::LayoutGrid => &[
                "M4 3H9A1 1 0 0 1 10 4V9A1 1 0 0 1 9 10H4A1 1 0 0 1 3 9V4A1 1 0 0 1 4 3Z",
                "M15 3H20A1 1 0 0 1 21 4V9A1 1 0 0 1 20 10H15A1 1 0 0 1 14 9V4A1 1 0 0 1 15 3Z",
                "M15 14H20A1 1 0 0 1 21 15V20A1 1 0 0 1 20 21H15A1 1 0 0 1 14 20V15A1 1 0 0 1 15 14Z",
                "M4 14H9A1 1 0 0 1 10 15V20A1 1 0 0 1 9 21H4A1 1 0 0 1 3 20V15A1 1 0 0 1 4 14Z",
            ],
            Self::Columns2 => {
                &["M5 3H19A2 2 0 0 1 21 5V19A2 2 0 0 1 19 21H5A2 2 0 0 1 3 19V5A2 2 0 0 1 5 3Z", "M12 3v18"]
            }
            Self::Repeat => {
                &["m17 2 4 4-4 4", "M3 11v-1a4 4 0 0 1 4-4h14", "m7 22-4-4 4-4", "M21 13v1a4 4 0 0 1-4 4H3"]
            }
            Self::GalleryHorizontal => {
                &["M2 3v18", "M8 3H16A2 2 0 0 1 18 5V19A2 2 0 0 1 16 21H8A2 2 0 0 1 6 19V5A2 2 0 0 1 8 3Z", "M22 3v18"]
            }
            Self::StickyNote => &[
                "M21 9a2.4 2.4 0 0 0-.706-1.706l-3.588-3.588A2.4 2.4 0 0 0 15 3H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2z",
                "M15 3v5a1 1 0 0 0 1 1h5",
            ],
            Self::Monitor => &[
                "M4 3H20A2 2 0 0 1 22 5V15A2 2 0 0 1 20 17H4A2 2 0 0 1 2 15V5A2 2 0 0 1 4 3Z",
                "M8 21L16 21",
                "M12 17L12 21",
            ],
            Self::Keyboard => &[
                "M10 8h.01",
                "M12 12h.01",
                "M14 8h.01",
                "M16 12h.01",
                "M18 8h.01",
                "M6 8h.01",
                "M7 16h10",
                "M8 12h.01",
                "M4 4H20A2 2 0 0 1 22 6V18A2 2 0 0 1 20 20H4A2 2 0 0 1 2 18V6A2 2 0 0 1 4 4Z",
            ],
            Self::ListChecks => &["M13 5h8", "M13 12h8", "M13 19h8", "m3 17 2 2 4-4", "m3 7 2 2 4-4"],
            Self::SquareDashed => &[
                "M5 3a2 2 0 0 0-2 2",
                "M19 3a2 2 0 0 1 2 2",
                "M21 19a2 2 0 0 1-2 2",
                "M5 21a2 2 0 0 1-2-2",
                "M9 3h1",
                "M9 21h1",
                "M14 3h1",
                "M14 21h1",
                "M3 9v1",
                "M21 9v1",
                "M3 14v1",
                "M21 14v1",
            ],
            Self::Blend => &["M8 9A7 7 0 1 0 22 9A7 7 0 1 0 8 9Z", "M2 15A7 7 0 1 0 16 15A7 7 0 1 0 2 15Z"],
            Self::Film => &[
                "M5 3H19A2 2 0 0 1 21 5V19A2 2 0 0 1 19 21H5A2 2 0 0 1 3 19V5A2 2 0 0 1 5 3Z",
                "M7 3v18",
                "M3 7.5h4",
                "M3 12h18",
                "M3 16.5h4",
                "M17 3v18",
                "M17 7.5h4",
                "M17 16.5h4",
            ],
            Self::Layers => &[
                "M12.83 2.18a2 2 0 0 0-1.66 0L2.6 6.08a1 1 0 0 0 0 1.83l8.58 3.91a2 2 0 0 0 1.66 0l8.58-3.9a1 1 0 0 0 0-1.83z",
                "M2 12a1 1 0 0 0 .58.91l8.6 3.91a2 2 0 0 0 1.65 0l8.58-3.9A1 1 0 0 0 22 12",
                "M2 17a1 1 0 0 0 .58.91l8.6 3.91a2 2 0 0 0 1.65 0l8.58-3.9A1 1 0 0 0 22 17",
            ],
            Self::PanelTop => {
                &["M5 3H19A2 2 0 0 1 21 5V19A2 2 0 0 1 19 21H5A2 2 0 0 1 3 19V5A2 2 0 0 1 5 3Z", "M3 9h18"]
            }
            Self::Image => &[
                "M5 3H19A2 2 0 0 1 21 5V19A2 2 0 0 1 19 21H5A2 2 0 0 1 3 19V5A2 2 0 0 1 5 3Z",
                "M7 9A2 2 0 1 0 11 9A2 2 0 1 0 7 9Z",
                "m21 15-3.086-3.086a2 2 0 0 0-2.828 0L6 21",
            ],
            Self::Mountain => &[
                "M9.895 2.553a1 1 0 0 0-1.777-.021l-.061.135-6 17A1 1 0 0 0 3 21h18a1 1 0 0 0 .942-1.336l-5-14a1 1 0 0 0-1.717-.296l-1.208 1.993a1 1 0 0 1-1.752-.067z",
            ],
            Self::LayoutDashboard => &[
                "M4 3H9A1 1 0 0 1 10 4V11A1 1 0 0 1 9 12H4A1 1 0 0 1 3 11V4A1 1 0 0 1 4 3Z",
                "M15 3H20A1 1 0 0 1 21 4V7A1 1 0 0 1 20 8H15A1 1 0 0 1 14 7V4A1 1 0 0 1 15 3Z",
                "M15 12H20A1 1 0 0 1 21 13V20A1 1 0 0 1 20 21H15A1 1 0 0 1 14 20V13A1 1 0 0 1 15 12Z",
                "M4 16H9A1 1 0 0 1 10 17V20A1 1 0 0 1 9 21H4A1 1 0 0 1 3 20V17A1 1 0 0 1 4 16Z",
            ],
            Self::Gauge => &["m12 14 4-4", "M3.34 19a10 10 0 1 1 17.32 0"],
            Self::Folder => &[
                "M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z",
            ],
            Self::Lightbulb => &[
                "M15 14c.2-1 .7-1.7 1.5-2.5 1-.9 1.5-2.2 1.5-3.5A6 6 0 0 0 6 8c0 1 .2 2.2 1.5 3.5.7.7 1.3 1.5 1.5 2.5",
                "M9 18h6",
                "M10 22h4",
            ],
            Self::Plug => &[
                "M12 22v-5",
                "M15 8V2",
                "M17 8a1 1 0 0 1 1 1v4a4 4 0 0 1-4 4h-4a4 4 0 0 1-4-4V9a1 1 0 0 1 1-1z",
                "M9 8V2",
            ],
            Self::Power => &["M12 2v10", "M18.4 6.6a9 9 0 1 1-12.77.04"],
            Self::LogIn => &["m10 17 5-5-5-5", "M15 12H3", "M15 3h4a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2h-4"],
            Self::FileText => &[
                "M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z",
                "M14 2v5a1 1 0 0 0 1 1h5",
                "M10 9H8",
                "M16 13H8",
                "M16 17H8",
            ],
            Self::Save => &[
                "M15.2 3a2 2 0 0 1 1.4.6l3.8 3.8a2 2 0 0 1 .6 1.4V19a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z",
                "M17 21v-7a1 1 0 0 0-1-1H8a1 1 0 0 0-1 1v7",
                "M7 3v4a1 1 0 0 0 1 1h7",
            ],
            Self::Bell => &[
                "M10.268 21a2 2 0 0 0 3.464 0",
                "M3.262 15.326A1 1 0 0 0 4 17h16a1 1 0 0 0 .74-1.673C19.41 13.956 18 12.499 18 8A6 6 0 0 0 6 8c0 4.499-1.411 5.956-2.738 7.326",
            ],
            Self::Settings => &[
                "M9.671 4.136a2.34 2.34 0 0 1 4.659 0 2.34 2.34 0 0 0 3.319 1.915 2.34 2.34 0 0 1 2.33 4.033 2.34 2.34 0 0 0 0 3.831 2.34 2.34 0 0 1-2.33 4.033 2.34 2.34 0 0 0-3.319 1.915 2.34 2.34 0 0 1-4.659 0 2.34 2.34 0 0 0-3.32-1.915 2.34 2.34 0 0 1-2.33-4.033 2.34 2.34 0 0 0 0-3.831A2.34 2.34 0 0 1 6.35 6.051a2.34 2.34 0 0 0 3.319-1.915",
                "M9 12A3 3 0 1 0 15 12A3 3 0 1 0 9 12Z",
            ],
            Self::Lock => &[
                "M5 11H19A2 2 0 0 1 21 13V20A2 2 0 0 1 19 22H5A2 2 0 0 1 3 20V13A2 2 0 0 1 5 11Z",
                "M7 11V7a5 5 0 0 1 10 0v4",
            ],
            Self::Ellipsis => &[
                "M11 12A1 1 0 1 0 13 12A1 1 0 1 0 11 12Z",
                "M18 12A1 1 0 1 0 20 12A1 1 0 1 0 18 12Z",
                "M4 12A1 1 0 1 0 6 12A1 1 0 1 0 4 12Z",
            ],
            Self::Palette => &[
                "M12 22a1 1 0 0 1 0-20 10 9 0 0 1 10 9 5 5 0 0 1-5 5h-2.25a1.75 1.75 0 0 0-1.4 2.8l.3.4a1.75 1.75 0 0 1-1.4 2.8z",
                "M13 6.5A0.5 0.5 0 1 0 14 6.5A0.5 0.5 0 1 0 13 6.5Z",
                "M17 10.5A0.5 0.5 0 1 0 18 10.5A0.5 0.5 0 1 0 17 10.5Z",
                "M6 12.5A0.5 0.5 0 1 0 7 12.5A0.5 0.5 0 1 0 6 12.5Z",
                "M8 7.5A0.5 0.5 0 1 0 9 7.5A0.5 0.5 0 1 0 8 7.5Z",
            ],
            Self::Search => &["m21 21-4.34-4.34", "M3 11A8 8 0 1 0 19 11A8 8 0 1 0 3 11Z"],
            Self::ChevronDown => &["m6 9 6 6 6-6"],
            Self::ChevronRight => &["m9 18 6-6-6-6"],
            Self::ArrowLeft => &["m12 19-7-7 7-7", "M19 12H5"],
            Self::ArrowRight => &["M5 12h14", "m12 5 7 7-7 7"],
            Self::Undo2 => &["M9 14 4 9l5-5", "M4 9h10.5a5.5 5.5 0 0 1 5.5 5.5 5.5 5.5 0 0 1-5.5 5.5H11"],
            Self::Redo2 => &["m15 14 5-5-5-5", "M20 9H9.5A5.5 5.5 0 0 0 4 14.5 5.5 5.5 0 0 0 9.5 20H13"],
            Self::Minus => &["M5 12h14"],
            Self::Plus => &["M5 12h14", "M12 5v14"],
            Self::Square => &["M5 3H19A2 2 0 0 1 21 5V19A2 2 0 0 1 19 21H5A2 2 0 0 1 3 19V5A2 2 0 0 1 5 3Z"],
            Self::Copy => &[
                "M10 8H20A2 2 0 0 1 22 10V20A2 2 0 0 1 20 22H10A2 2 0 0 1 8 20V10A2 2 0 0 1 10 8Z",
                "M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2",
            ],
            Self::X => &["M18 6 6 18", "m6 6 12 12"],
            Self::Info => &["M2 12A10 10 0 1 0 22 12A10 10 0 1 0 2 12Z", "M12 16v-4", "M12 8h.01"],
            Self::TriangleAlert => {
                &["m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3", "M12 9v4", "M12 17h.01"]
            }
            Self::OctagonX => &[
                "m15 9-6 6",
                "M2.586 16.726A2 2 0 0 1 2 15.312V8.688a2 2 0 0 1 .586-1.414l4.688-4.688A2 2 0 0 1 8.688 2h6.624a2 2 0 0 1 1.414.586l4.688 4.688A2 2 0 0 1 22 8.688v6.624a2 2 0 0 1-.586 1.414l-4.688 4.688a2 2 0 0 1-1.414.586H8.688a2 2 0 0 1-1.414-.586z",
                "m9 9 6 6",
            ],
            Self::CircleCheck => &["M2 12A10 10 0 1 0 22 12A10 10 0 1 0 2 12Z", "m16 9-5.5 5.5L8 12"],
            Self::Circle => &["M2 12A10 10 0 1 0 22 12A10 10 0 1 0 2 12Z"],
            Self::Play => &["M5 5a2 2 0 0 1 3.008-1.728l11.997 6.998a2 2 0 0 1 .003 3.458l-12 7A2 2 0 0 1 5 19z"],
            Self::RefreshCw => &[
                "M3 12a9 9 0 0 1 9-9 9.75 9.75 0 0 1 6.74 2.74L21 8",
                "M21 3v5h-5",
                "M21 12a9 9 0 0 1-9 9 9.75 9.75 0 0 1-6.74-2.74L3 16",
                "M8 16H3v5",
            ],
            Self::CircleDot => {
                &["M11 12A1 1 0 1 0 13 12A1 1 0 1 0 11 12Z", "M2 12A10 10 0 1 0 22 12A10 10 0 1 0 2 12Z"]
            }
            Self::GripVertical => &[
                "M8 12A1 1 0 1 0 10 12A1 1 0 1 0 8 12Z",
                "M8 5A1 1 0 1 0 10 5A1 1 0 1 0 8 5Z",
                "M8 19A1 1 0 1 0 10 19A1 1 0 1 0 8 19Z",
                "M14 12A1 1 0 1 0 16 12A1 1 0 1 0 14 12Z",
                "M14 5A1 1 0 1 0 16 5A1 1 0 1 0 14 5Z",
                "M14 19A1 1 0 1 0 16 19A1 1 0 1 0 14 19Z",
            ],
        }
    }
}

/// The sign of a finding: a triangle for a warning, an octagon for an error.
pub(crate) const fn severity_symbol(severity: Severity) -> Symbol {
    match severity {
        Severity::Error => Symbol::OctagonX,
        Severity::Warning => Symbol::TriangleAlert,
    }
}

/// One stroke of a symbol: a polyline on the 24-unit grid, closed or open.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Subpath {
    pub(crate) points: Vec<Pos2>,
    pub(crate) closed: bool,
}

/// Why path data could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ParseError(String);

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Reads SVG path data (`d`) into polylines: curves and arcs cut into short straight pieces.
pub(crate) fn parse(d: &str) -> Result<Vec<Subpath>, ParseError> {
    let mut p = PathParser { s: d.as_bytes(), i: 0 };
    let mut out: Vec<Subpath> = Vec::new();
    let mut current: Option<Subpath> = None;
    let mut pos = Pos2::ZERO;
    let mut start = Pos2::ZERO;
    // The second control point of the last C/S and the control point of the last Q/T (for the
    // reflections of S and T).
    let mut last_cubic: Option<Pos2> = None;
    let mut last_quad: Option<Pos2> = None;
    let mut command: Option<u8> = None;
    loop {
        p.skip_separators();
        let Some(&c) = p.s.get(p.i) else { break };
        if c.is_ascii_alphabetic() {
            p.i += 1;
            command = Some(c);
        } else if command.is_none() {
            return Err(ParseError(format!("number before the first command at {}", p.i)));
        }
        let Some(cmd) = command else { break };
        let relative = cmd.is_ascii_lowercase();
        let base = if relative { pos.to_vec2() } else { Vec2::ZERO };
        let mut cubic = None;
        let mut quad = None;
        match cmd.to_ascii_uppercase() {
            b'M' => {
                let to = p.point()? + base;
                out.extend(current.take().filter(|sp| sp.points.len() > 1));
                current = Some(Subpath { points: vec![to], closed: false });
                pos = to;
                start = to;
                // Further pairs after a move are lines.
                command = Some(if relative { b'l' } else { b'L' });
            }
            b'L' => {
                pos = p.point()? + base;
                line_to(&mut current, pos);
            }
            b'H' => {
                pos.x = p.number()? + base.x;
                line_to(&mut current, pos);
            }
            b'V' => {
                pos.y = p.number()? + base.y;
                line_to(&mut current, pos);
            }
            b'C' => {
                let (c1, c2, to) = (p.point()? + base, p.point()? + base, p.point()? + base);
                cubic_to(&mut current, pos, c1, c2, to);
                cubic = Some(c2);
                pos = to;
            }
            b'S' => {
                let c1 = last_cubic.map_or(pos, |c| pos + (pos - c));
                let (c2, to) = (p.point()? + base, p.point()? + base);
                cubic_to(&mut current, pos, c1, c2, to);
                cubic = Some(c2);
                pos = to;
            }
            b'Q' => {
                let (c, to) = (p.point()? + base, p.point()? + base);
                quad_to(&mut current, pos, c, to);
                quad = Some(c);
                pos = to;
            }
            b'T' => {
                let c = last_quad.map_or(pos, |q| pos + (pos - q));
                let to = p.point()? + base;
                quad_to(&mut current, pos, c, to);
                quad = Some(c);
                pos = to;
            }
            b'A' => {
                let radii = vec2(p.number()?.abs(), p.number()?.abs());
                let rotation = p.number()?;
                let (large, sweep) = (p.flag()?, p.flag()?);
                let to = p.point()? + base;
                arc_to(&mut current, pos, radii, rotation, large, sweep, to);
                pos = to;
            }
            b'Z' => {
                if let Some(mut sp) = current.take().filter(|sp| sp.points.len() > 1) {
                    sp.closed = true;
                    // The closing point is implied by `closed`.
                    if sp.points.len() > 1 && sp.points.last().is_some_and(|l| l.distance(sp.points[0]) < 1e-3) {
                        sp.points.pop();
                    }
                    out.push(sp);
                }
                pos = start;
                // A command after Z without M starts at the start of the closed path.
                current = Some(Subpath { points: vec![pos], closed: false });
                command = None;
            }
            other => return Err(ParseError(format!("unknown command {:?}", other as char))),
        }
        last_cubic = cubic;
        last_quad = quad;
    }
    // A lone point (the start a Z leaves behind, or a move without a line) is no stroke; dots
    // are written as very short lines ("M12 8h.01").
    out.extend(current.take().filter(|sp| sp.points.len() > 1));
    Ok(out)
}

fn line_to(current: &mut Option<Subpath>, to: Pos2) {
    current.get_or_insert_with(|| Subpath { points: vec![Pos2::ZERO], closed: false }).points.push(to);
}

/// The number of straight pieces for a curve whose control polygon is `length` long.
fn pieces(length: f32) -> usize {
    // Truncation is intended: the count is small and positive.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let n = (length / FLATTEN_STEP).ceil().clamp(2.0, 24.0) as usize;
    n
}

fn cubic_to(current: &mut Option<Subpath>, from: Pos2, c1: Pos2, c2: Pos2, to: Pos2) {
    let n = pieces(from.distance(c1) + c1.distance(c2) + c2.distance(to));
    for k in 1..=n {
        #[allow(clippy::cast_precision_loss)]
        let t = k as f32 / n as f32;
        let u = 1.0 - t;
        let point = from.to_vec2() * (u * u * u)
            + c1.to_vec2() * (3.0 * u * u * t)
            + c2.to_vec2() * (3.0 * u * t * t)
            + to.to_vec2() * (t * t * t);
        line_to(current, point.to_pos2());
    }
}

fn quad_to(current: &mut Option<Subpath>, from: Pos2, c: Pos2, to: Pos2) {
    let n = pieces(from.distance(c) + c.distance(to));
    for k in 1..=n {
        #[allow(clippy::cast_precision_loss)]
        let t = k as f32 / n as f32;
        let u = 1.0 - t;
        let point = from.to_vec2() * (u * u) + c.to_vec2() * (2.0 * u * t) + to.to_vec2() * (t * t);
        line_to(current, point.to_pos2());
    }
}

/// An elliptical arc from `from` to `to` (SVG implementation notes, F.6.5: from the end points
/// to the centre, then points along the angle).
fn arc_to(
    current: &mut Option<Subpath>,
    from: Pos2,
    radii: Vec2,
    rotation_deg: f32,
    large: bool,
    sweep: bool,
    to: Pos2,
) {
    if from.distance(to) < 1e-6 {
        return;
    }
    if radii.x < 1e-6 || radii.y < 1e-6 {
        line_to(current, to);
        return;
    }
    let (sin, cos) = rotation_deg.to_radians().sin_cos();
    let half = (from - to) / 2.0;
    let x1 = cos * half.x + sin * half.y;
    let y1 = -sin * half.x + cos * half.y;
    let (mut rx, mut ry) = (radii.x, radii.y);
    let lambda = x1 * x1 / (rx * rx) + y1 * y1 / (ry * ry);
    if lambda > 1.0 {
        rx *= lambda.sqrt();
        ry *= lambda.sqrt();
    }
    let num = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1;
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let sign = if large == sweep { -1.0 } else { 1.0 };
    let coef = sign * (num / den).max(0.0).sqrt();
    let cx1 = coef * rx * y1 / ry;
    let cy1 = -coef * ry * x1 / rx;
    let mid = (from.to_vec2() + to.to_vec2()) / 2.0;
    let center = vec2(cos * cx1 - sin * cy1, sin * cx1 + cos * cy1) + mid;
    let angle = |ux: f32, uy: f32| uy.atan2(ux);
    let theta1 = angle((x1 - cx1) / rx, (y1 - cy1) / ry);
    let mut delta = angle((-x1 - cx1) / rx, (-y1 - cy1) / ry) - theta1;
    if sweep && delta < 0.0 {
        delta += std::f32::consts::TAU;
    } else if !sweep && delta > 0.0 {
        delta -= std::f32::consts::TAU;
    }
    let n = pieces(delta.abs() * rx.max(ry));
    for k in 1..=n {
        #[allow(clippy::cast_precision_loss)]
        let theta = theta1 + delta * k as f32 / n as f32;
        let (s, c) = theta.sin_cos();
        let point = if k == n {
            to
        } else {
            (center + vec2(rx * c * cos - ry * s * sin, rx * c * sin + ry * s * cos)).to_pos2()
        };
        line_to(current, point);
    }
}

/// Reads numbers and flags of path data.
struct PathParser<'a> {
    s: &'a [u8],
    i: usize,
}

impl PathParser<'_> {
    fn skip_separators(&mut self) {
        while self.s.get(self.i).is_some_and(|c| c.is_ascii_whitespace() || *c == b',') {
            self.i += 1;
        }
    }

    fn number(&mut self) -> Result<f32, ParseError> {
        self.skip_separators();
        let start = self.i;
        if self.s.get(self.i).is_some_and(|c| *c == b'-' || *c == b'+') {
            self.i += 1;
        }
        let mut dot = false;
        while let Some(&c) = self.s.get(self.i) {
            if c.is_ascii_digit() {
                self.i += 1;
            } else if c == b'.' && !dot {
                dot = true;
                self.i += 1;
            } else if (c == b'e' || c == b'E') && self.i > start {
                self.i += 1;
                if self.s.get(self.i).is_some_and(|c| *c == b'-' || *c == b'+') {
                    self.i += 1;
                }
            } else {
                break;
            }
        }
        std::str::from_utf8(&self.s[start..self.i])
            .ok()
            .and_then(|t| t.parse::<f32>().ok())
            .filter(|v| v.is_finite())
            .ok_or_else(|| ParseError(format!("expected a number at {start}")))
    }

    fn point(&mut self) -> Result<Pos2, ParseError> {
        Ok(pos2(self.number()?, self.number()?))
    }

    /// The flags of an arc are single digits and may be written without separators ("011").
    fn flag(&mut self) -> Result<bool, ParseError> {
        self.skip_separators();
        let flag = match self.s.get(self.i) {
            Some(b'0') => false,
            Some(b'1') => true,
            _ => return Err(ParseError(format!("expected a flag at {}", self.i))),
        };
        self.i += 1;
        Ok(flag)
    }
}

/// The strokes of `symbol`, read from its path data (an error if the data is broken).
#[cfg(test)]
pub(crate) fn strokes(symbol: Symbol) -> Result<Vec<Subpath>, ParseError> {
    let mut out = Vec::new();
    for d in symbol.paths() {
        out.extend(parse(d)?);
    }
    Ok(out)
}

/// The strokes of `symbol`, read once.
fn geometry(symbol: Symbol) -> &'static [Subpath] {
    static CACHE: OnceLock<Vec<Vec<Subpath>>> = OnceLock::new();
    let all = CACHE.get_or_init(|| {
        Symbol::ALL.iter().map(|s| s.paths().iter().flat_map(|d| parse(d).unwrap_or_default()).collect()).collect()
    });
    all.get(symbol as usize).map_or(&[], Vec::as_slice)
}

/// Draws `symbol` centred in `rect` (as large as the shorter side), with its corner on the pixel
/// grid so that straight strokes stay sharp.
pub(crate) fn paint(painter: &egui::Painter, rect: Rect, symbol: Symbol, color: Color32) {
    let size = rect.width().min(rect.height());
    if size <= 0.0 {
        return;
    }
    let origin = (rect.center() - Vec2::splat(size / 2.0)).round_to_pixels(painter.pixels_per_point());
    let scale = size / VIEW_BOX;
    let width = STROKE * scale;
    let stroke = egui::Stroke::new(width, color);
    let at = |p: Pos2| origin + p.to_vec2() * scale;
    for sp in geometry(symbol) {
        let points: Vec<Pos2> = sp.points.iter().map(|p| at(*p)).collect();
        let length: f32 = points.windows(2).map(|w| w[0].distance(w[1])).sum();
        let (Some(&first), Some(&last)) = (points.first(), points.last()) else { continue };
        if !sp.closed && length < width / 2.0 {
            // A dot ("h.01"): only its round end is seen.
            painter.circle_filled(first, width / 2.0, color);
        } else if sp.closed {
            painter.add(egui::epaint::PathShape::closed_line(points, stroke));
        } else {
            painter.add(egui::epaint::PathShape::line(points, stroke));
            // Round ends.
            painter.circle_filled(first, width / 2.0, color);
            painter.circle_filled(last, width / 2.0, color);
        }
    }
}

/// `symbol` as a widget of `size` points in `color` (only for hovering).
pub(crate) fn show(ui: &mut Ui, symbol: Symbol, size: f32, color: Color32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    if ui.is_rect_visible(rect) {
        paint(ui.painter(), rect, symbol, color);
    }
    resp
}

/// A symbol in front of a label (a sign before a message): the symbol at the height of the first
/// line, the text wrapping beside it. Returns the response of both.
pub(crate) fn label(ui: &mut Ui, symbol: Symbol, color: Color32, text: impl Into<egui::WidgetText>) -> egui::Response {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let line = ui.text_style_height(&egui::TextStyle::Body);
        let (rect, icon) = ui.allocate_exact_size(vec2(SIZE_SMALL, line.max(SIZE_SMALL)), Sense::hover());
        if ui.is_rect_visible(rect) {
            paint(ui.painter(), rect, symbol, color);
        }
        let text = ui.add(egui::Label::new(text).wrap());
        icon.union(text)
    })
    .inner
}

/// The id of the place a symbol takes in a button.
fn atom_id() -> egui::Id {
    egui::Id::new("tessera-symbol")
}

/// A button with `symbol` in front of `text`, small or normal, `enabled` or greyed out. The
/// symbol takes the text colour of the button.
pub(crate) fn button(
    ui: &mut Ui,
    enabled: bool,
    symbol: Symbol,
    text: impl Into<egui::WidgetText>,
    small: bool,
) -> egui::Response {
    let size = if small { SIZE_SMALL } else { SIZE };
    ui.add_enabled_ui(enabled, |ui| {
        let atoms = (egui::Atom::custom(atom_id(), Vec2::splat(size)), text.into());
        let button = egui::Button::new(atoms);
        let out = if small { button.small() } else { button }.atom_ui(ui);
        if let Some(rect) = out.rect(atom_id()) {
            let color = ui.style().interact(&out.response).text_color();
            paint(ui.painter(), rect, symbol, color);
        }
        out.response
    })
    .inner
}

/// A button that shows only `symbol`; `label` names it for screen readers (and is shown when the
/// pointer rests on it). `frame`: with the button's background, or only under the pointer.
pub(crate) fn icon_button(
    ui: &mut Ui,
    enabled: bool,
    symbol: Symbol,
    label: &str,
    size: f32,
    frame: bool,
) -> egui::Response {
    ui.add_enabled_ui(enabled, |ui| {
        let button = egui::Button::new(egui::Atom::custom(atom_id(), Vec2::splat(size)));
        let button = if size < SIZE { button.small() } else { button };
        let button = button.frame(frame).frame_when_inactive(frame);
        let out = button.atom_ui(ui);
        let resp = out.response.clone();
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label));
        if let Some(rect) = out.rect(atom_id()) {
            let color = ui.style().interact(&resp).text_color();
            paint(ui.painter(), rect, symbol, color);
        }
        resp.on_hover_text(label)
    })
    .inner
}

/// A button that shows only `symbol` and stays pressed while `selected` (a mode that is on);
/// `label` names it as for [`icon_button`].
pub(crate) fn icon_toggle(ui: &mut Ui, selected: bool, symbol: Symbol, label: &str) -> egui::Response {
    let out = egui::Button::new(egui::Atom::custom(atom_id(), Vec2::splat(SIZE_SMALL)))
        .small()
        .selected(selected)
        .atom_ui(ui);
    let resp = out.response.clone();
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, ui.is_enabled(), selected, label));
    if let Some(rect) = out.rect(atom_id()) {
        let color = ui.style().interact_selectable(&resp, selected).text_color();
        paint(ui.painter(), rect, symbol, color);
    }
    resp.on_hover_text(label)
}

/// A button with `symbol` (and `text`, if any) that opens a menu with `content`, like
/// [`egui::containers::menu::MenuButton`]. A button without text is named by `label` for screen
/// readers and the pointer; with text, `label` is not used.
pub(crate) fn menu_button<R>(
    ui: &mut Ui,
    symbol: Symbol,
    text: Option<&str>,
    label: &str,
    small: bool,
    content: impl FnOnce(&mut Ui) -> R,
) -> (egui::Response, Option<egui::InnerResponse<R>>) {
    let size = if small { SIZE_SMALL } else { SIZE };
    let atom = egui::Atom::custom(atom_id(), Vec2::splat(size));
    let button = match text {
        Some(t) => egui::Button::new((atom, t)),
        None => egui::Button::new(atom),
    };
    let button = if small { button.small() } else { button };
    let (resp, inner) = egui::containers::menu::MenuButton::from_button(button).ui(ui, content);
    if ui.is_rect_visible(resp.rect) {
        // The symbol is the first atom: in the middle of a button without text, else at its left.
        let center = match text {
            Some(_) => pos2(resp.rect.left() + ui.spacing().button_padding.x + size / 2.0, resp.rect.center().y),
            None => resp.rect.center(),
        };
        let color = ui.style().interact(&resp).text_color();
        paint(ui.painter(), Rect::from_center_size(center, Vec2::splat(size)), symbol, color);
    }
    let resp = if text.is_none() {
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
        resp.on_hover_text(label)
    } else {
        resp
    };
    (resp, inner)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    /// Every symbol has path data that the parser reads, with strokes inside the 24-unit grid.
    #[test]
    fn every_symbol_has_valid_paths() {
        for (i, symbol) in Symbol::ALL.iter().enumerate() {
            assert_eq!(*symbol as usize, i, "ALL is in the order of the declaration");
            assert!(!symbol.paths().is_empty(), "{symbol:?} has paths");
            for d in symbol.paths() {
                let subpaths = parse(d).unwrap_or_else(|e| panic!("{symbol:?}: {d}: {e}"));
                assert!(!subpaths.is_empty(), "{symbol:?}: {d} draws something");
                for p in subpaths.iter().flat_map(|s| &s.points) {
                    assert!((-0.01..=24.01).contains(&p.x) && (-0.01..=24.01).contains(&p.y), "{symbol:?}: {d}: {p:?}");
                }
            }
            assert!(!geometry(*symbol).is_empty());
        }
    }

    #[test]
    fn parses_relative_and_absolute_commands() {
        let s = parse("M2 3h4v2H1V0l1 1L3 3z").unwrap();
        assert_eq!(s.len(), 1);
        assert!(s[0].closed);
        assert_eq!(
            s[0].points,
            vec![
                pos2(2.0, 3.0),
                pos2(6.0, 3.0),
                pos2(6.0, 5.0),
                pos2(1.0, 5.0),
                pos2(1.0, 0.0),
                pos2(2.0, 1.0),
                pos2(3.0, 3.0)
            ]
        );
        // Implicit lines after a move, numbers without separators.
        let s = parse("m12 19-7-7 7-7M19 12H5").unwrap();
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].points, vec![pos2(12.0, 19.0), pos2(5.0, 12.0), pos2(12.0, 5.0)]);
        assert_eq!(s[1].points, vec![pos2(19.0, 12.0), pos2(5.0, 12.0)]);
        // ".5.5" are two numbers.
        let s = parse("M.5.5L1 1").unwrap();
        assert_eq!(s[0].points[0], pos2(0.5, 0.5));
    }

    #[test]
    fn curves_and_arcs_end_where_they_should() {
        let close = |a: Pos2, b: Pos2| a.distance(b) < 1e-3;
        let s = parse("M0 0C0 10 10 10 10 0S20 -10 20 0Q25 5 30 0T40 0").unwrap();
        let pts = &s[0].points;
        assert!(close(*pts.last().unwrap(), pos2(40.0, 0.0)));
        assert!(pts.iter().any(|p| close(*p, pos2(10.0, 0.0))) && pts.iter().any(|p| close(*p, pos2(20.0, 0.0))));
        // A full circle of radius 10 around (12, 12), as the copied <circle> elements are written.
        let s = parse("M2 12A10 10 0 1 0 22 12A10 10 0 1 0 2 12Z").unwrap();
        assert!(s[0].closed);
        for p in &s[0].points {
            assert!((p.distance(pos2(12.0, 12.0)) - 10.0).abs() < 1e-3, "{p:?} on the circle");
        }
        // The flags of an arc may be written together; the sweep decides the side.
        let s = parse("M0 0a5 5 0 0110 0").unwrap();
        assert!(s[0].points.iter().all(|p| p.y <= 1e-3), "sweep 1 from left to right goes up: {:?}", s[0].points);
        let s = parse("M0 0a5 5 0 0 0 10 0").unwrap();
        assert!(s[0].points.iter().all(|p| p.y >= -1e-3), "sweep 0 goes down");
    }

    #[test]
    fn bad_path_data_is_an_error() {
        assert!(parse("12 3").is_err());
        assert!(parse("M1").is_err());
        assert!(parse("M1 1X2").is_err());
        assert!(parse("M0 0A1 1 0 2 0 3 3").is_err());
    }

    /// The symbol is drawn inside its rectangle, in the colour given, with its stroke scaled.
    #[test]
    fn paints_inside_the_rect() {
        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(pos2(10.0, 20.0), Vec2::splat(SIZE));
        let out = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| paint(ui.painter(), rect, Symbol::Info, Color32::RED));
        });
        let shapes: Vec<_> = out.shapes.iter().map(|c| &c.shape).collect();
        let paths: Vec<_> =
            shapes.iter().filter_map(|s| if let egui::Shape::Path(p) = s { Some(p) } else { None }).collect();
        assert!(!paths.is_empty());
        for p in &paths {
            assert!((p.stroke.width - STROKE * SIZE / VIEW_BOX).abs() < 1e-4);
            assert_eq!(p.stroke.color, egui::epaint::ColorMode::Solid(Color32::RED));
            assert!(p.points.iter().all(|q| rect.expand(0.01).contains(*q)), "{:?}", p.points);
        }
        // The dot of "info" is a filled circle.
        assert!(shapes.iter().any(|s| matches!(s, egui::Shape::Circle(c) if c.fill == Color32::RED)));
    }
}

#[cfg(test)]
#[path = "review_p6a20.rs"]
mod review_p6a20;
