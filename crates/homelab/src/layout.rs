//! The geometry of a tile: a list of [`Shape`]s in pixels, the same for the wallpaper (Direct2D
//! in `tessera-fx`) and the preview of the settings application (egui).
//!
//! A tile looks like one of the homepage's info bar (`#hl-info`): no card, an icon of 20 pixels
//! on the left, columns of 104 pixels with rows of 12-pixel text, a value on the left and a grey
//! tag or a small icon on the right, and a bar of 4 pixels below; the name is centred below.
//! A second column is set off by a short rule: 24 pixels high (1.5rem, as on the homepage) and
//! centred on the body, so that it reads as a part of the tile and not as the line
//! between two tiles. As on the homepage (whose tiles all stretch to the tallest one), the tiles
//! of one surface share the height of their body ([`body_of`], [`layout_in`]): the tallest content
//! (three disks: three rows) sets it, the others centre their figures in it, so the names line
//! up. The body is at least two rows high. Rules lie on whole pixels horizontally.
//!
//! Sizes are given at 100 % and multiplied by `scale` (the monitor's DPI scale times the widget's
//! `scale`). Colours come from the widget's `color` (the text; default `#e2e8f0`, the info bar's
//! light text): tags at 60 %, the track of a bar at 20 % and its fill at 50 %; yellow
//! (`#fbbf24`, bars `#f59e0b`) and red (`#f87171`, bars `#ef4444`) as on the homepage.

use crate::view::{Icon, Metric, TileView, Tone};

/// Space above and below a tile.
const PAD_Y: f32 = 6.0;
/// The side of the big icon.
const ICON: f32 = 20.0;
/// Space between the icon and a column, and between two columns (on both sides of the rule).
const GAP: f32 = 12.0;
/// The width of a column (a second one includes its rule and the space after it).
pub const COLUMN: f32 = 104.0;
/// The width of a list (Crontab).
const LIST: f32 = 182.0;
/// The width of the rule between two columns.
const RULE: f32 = 1.0;
/// A line of text and its font size.
const LINE: f32 = 16.0;
const FONT: f32 = 12.0;
/// The bar below a value: space above it and its height.
const BAR_GAP: f32 = 2.0;
const BAR: f32 = 4.0;
/// One row: the text and the bar (also where there is no bar).
const ROW: f32 = LINE + BAR_GAP + BAR;
/// Space between rows, and between the lines of a list.
const ROW_GAP: f32 = 2.0;
const LIST_GAP: f32 = 3.2;
/// The width of the time in a list.
const TIME: f32 = 56.0;
/// The value starts this far inside its column.
const VALUE_INSET: f32 = 2.0;
/// Space between a value and its tag.
const TAG_GAP: f32 = 8.0;
/// The side of a small icon.
const MINI: f32 = 12.0;
/// Space between the body and the name.
const NAME_GAP: f32 = 4.0;
/// The body is at least two rows high.
const BODY: f32 = 2.0 * ROW + ROW_GAP;
/// The height of a rule between two columns (1.5rem on the homepage).
const RULE_HEIGHT: f32 = 24.0;
/// The highest body a shared height can ask for (ten rows).
const MAX_BODY: f32 = 10.0 * ROW + 9.0 * ROW_GAP;
/// Line widths of the icons, in units of their box.
const ICON_STROKE: f32 = 1.6;
const MINI_STROKE: f32 = 2.0;

/// A colour, straight (not premultiplied) RGBA.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgba(pub [u8; 4]);

impl Rgba {
    /// An opaque colour.
    #[must_use]
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self([r, g, b, 255])
    }

    /// The colour with its alpha multiplied by `opacity` (0–1).
    #[must_use]
    pub fn faded(self, opacity: f32) -> Self {
        let [r, g, b, a] = self.0;
        Self([r, g, b, (f32::from(a) * opacity.clamp(0.0, 1.0)).round() as u8])
    }

    /// As floats 0–1.
    #[must_use]
    pub fn to_f32(self) -> [f32; 4] {
        self.0.map(|c| f32::from(c) / 255.0)
    }
}

/// The default colour of the text: the info bar's light text (Tailwind slate-200).
pub const TEXT: Rgba = Rgba::rgb(0xe2, 0xe8, 0xf0);
/// Yellow values (amber-400).
pub const WARN: Rgba = Rgba::rgb(0xfb, 0xbf, 0x24);
/// Yellow bars (amber-500 at 85 %).
pub const WARN_BAR: Rgba = Rgba([0xf5, 0x9e, 0x0b, 217]);
/// Red values (red-400).
pub const CRITICAL: Rgba = Rgba::rgb(0xf8, 0x71, 0x71);
/// Red bars (red-500 at 85 %).
pub const CRITICAL_BAR: Rgba = Rgba([0xef, 0x44, 0x44, 217]);

/// A piece of text with its own size, weight and colour.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    /// The text.
    pub text: String,
    /// Font size in pixels.
    pub size: f32,
    /// Semibold.
    pub bold: bool,
    /// Its colour.
    pub color: Rgba,
}

/// Where a text sits in its box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    /// At the left edge.
    Left,
    /// At the right edge.
    Right,
    /// In the middle.
    Center,
}

/// One thing to draw, in pixels from the tile's top left corner.
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    /// A line of text: runs one after the other on a common baseline, vertically centred in
    /// `rect`, cut off with an ellipsis where it is wider than `rect`.
    Text {
        /// `[x, y, width, height]`.
        rect: [f32; 4],
        /// The pieces.
        runs: Vec<Run>,
        /// Left, right or centred.
        align: Align,
    },
    /// A value at the left of `rect` and a tag at its right edge, at least `gap` apart,
    /// vertically centred. The value is shown whole and the tag cut off with an ellipsis to fit
    /// after it; with `cut_value` the tag is shown whole (at most half the width) and the value
    /// is cut.
    Pair {
        /// `[x, y, width, height]`.
        rect: [f32; 4],
        /// The value.
        value: Run,
        /// The tag (empty: none).
        tag: Run,
        /// The least space between them.
        gap: f32,
        /// The value gives way instead of the tag.
        cut_value: bool,
    },
    /// A bar: a track and the filled part from the left, with round ends.
    Bar {
        /// `[x, y, width, height]` of the track.
        rect: [f32; 4],
        /// The filled fraction (0–1).
        fraction: f32,
        /// The track.
        track: Rgba,
        /// The filled part.
        fill: Rgba,
    },
    /// A filled rectangle: the rule between two columns.
    Rule {
        /// `[x, y, width, height]`.
        rect: [f32; 4],
        /// Its colour.
        color: Rgba,
    },
    /// An icon drawn with lines (and filled shapes) in a square.
    Icon {
        /// `[x, y, width, height]`.
        rect: [f32; 4],
        /// Which.
        icon: Icon,
        /// Line and fill colour.
        color: Rgba,
        /// Line width.
        stroke: f32,
    },
}

/// A tile laid out.
#[derive(Debug, Clone, PartialEq)]
pub struct TileLayout {
    /// Width and height in pixels.
    pub size: [f32; 2],
    /// What to draw, back to front.
    pub shapes: Vec<Shape>,
}

/// How a tile looks apart from its content.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    /// Pixels per pixel at 100 % (DPI scale × the widget's `scale`).
    pub scale: f32,
    /// The colour of the text and the icons; tags, bars and rules are lighter shades of it.
    pub color: Rgba,
    /// The opacity of the whole tile (0–1).
    pub opacity: f32,
}

/// The colours of a tile, faded by its opacity.
struct Palette {
    text: Rgba,
    tag: Rgba,
    time: Rgba,
    track: Rgba,
    fill: Rgba,
    warn: Rgba,
    critical: Rgba,
    warn_bar: Rgba,
    critical_bar: Rgba,
}

impl Palette {
    fn of(c: Rgba, o: f32) -> Self {
        Self {
            text: c.faded(o),
            tag: c.faded(0.6 * o),
            time: c.faded(0.85 * o),
            track: c.faded(0.2 * o),
            fill: c.faded(0.5 * o),
            warn: WARN.faded(o),
            critical: CRITICAL.faded(o),
            warn_bar: WARN_BAR.faded(o),
            critical_bar: CRITICAL_BAR.faded(o),
        }
    }

    const fn value(&self, tone: Tone) -> Rgba {
        match tone {
            Tone::Normal => self.text,
            Tone::Muted => self.tag,
            Tone::Warn => self.warn,
            Tone::Critical => self.critical,
        }
    }

    const fn bar(&self, tone: Tone) -> Rgba {
        match tone {
            Tone::Normal | Tone::Muted => self.fill,
            Tone::Warn => self.warn_bar,
            Tone::Critical => self.critical_bar,
        }
    }
}

/// Text in the tile's font size.
fn run(text: &str, color: Rgba, s: f32) -> Run {
    Run { text: text.to_owned(), size: FONT * s, bold: false, color }
}

fn column_height(rows: usize, list: bool) -> f32 {
    let (line, gap) = if list { (LINE, LIST_GAP) } else { (ROW, ROW_GAP) };
    line * rows as f32 + gap * rows.saturating_sub(1) as f32
}

/// The height of the body of `view` at 100 %: its tallest column, at least two rows.
#[must_use]
pub fn body_of(view: &TileView) -> f32 {
    view.columns.iter().map(|c| column_height(c.len(), view.list)).fold(BODY, f32::max)
}

/// Lays out `view` with its own body height ([`body_of`]).
#[must_use]
pub fn layout(view: &TileView, look: &Look) -> TileLayout {
    layout_in(view, look, 0.0)
}

/// Lays out `view` with a body at least `body` pixels high at 100 % (the tallest of the tiles
/// it stands with); its figures and its rules (24 pixels high) are centred in it.
#[must_use]
pub fn layout_in(view: &TileView, look: &Look, body: f32) -> TileLayout {
    let s = if look.scale.is_finite() && look.scale > 0.0 { look.scale } else { 1.0 };
    let o = if look.opacity.is_finite() { look.opacity.clamp(0.0, 1.0) } else { 1.0 };
    let pal = Palette::of(look.color, o);
    let full = if view.list { LIST } else { COLUMN };
    // At most ten rows, so that a wrong value cannot make a huge texture.
    let body = if body.is_finite() { body.clamp(0.0, MAX_BODY) } else { 0.0 }.max(body_of(view));
    let width = ICON + view.columns.len().max(1) as f32 * (GAP + full);
    let height = PAD_Y + body + NAME_GAP + LINE + PAD_Y;
    let mut shapes = vec![Shape::Icon {
        rect: [0.0, (PAD_Y + (body - ICON) / 2.0) * s, ICON * s, ICON * s],
        icon: view.icon,
        color: pal.text,
        stroke: ICON_STROKE * ICON / ICON_BOX * s,
    }];
    let mut x = ICON + GAP;
    for (i, rows) in view.columns.iter().enumerate() {
        let (cx, cw) = if i == 0 {
            (x, full)
        } else {
            shapes.push(Shape::Rule {
                // Short and centred on the body; on whole pixels horizontally, so that every rule
                // is equally sharp at any scale.
                rect: [
                    (x * s).round(),
                    (PAD_Y + (body - RULE_HEIGHT) / 2.0) * s,
                    (RULE * s).round().max(1.0),
                    RULE_HEIGHT * s,
                ],
                color: pal.track,
            });
            (x + RULE + GAP, full - RULE - GAP)
        };
        let mut y = PAD_Y + (body - column_height(rows.len(), view.list)) / 2.0;
        for m in rows {
            if view.list {
                list_line(&mut shapes, m, [cx, y, cw], &pal, s);
                y += LINE + LIST_GAP;
            } else {
                row(&mut shapes, m, [cx, y, cw], &pal, s);
                y += ROW + ROW_GAP;
            }
        }
        x += full + GAP;
    }
    shapes.push(Shape::Text {
        rect: [0.0, (PAD_Y + body + NAME_GAP) * s, width * s, LINE * s],
        runs: vec![run(&view.name, pal.text, s)],
        align: Align::Center,
    });
    TileLayout { size: [(width * s).round(), (height * s).round()], shapes }
}

/// A row at `[x, y, width]`: the value, the tag or small icon, the bar.
fn row(shapes: &mut Vec<Shape>, m: &Metric, [x, y, w]: [f32; 3], pal: &Palette, s: f32) {
    let value = run(&m.value, pal.value(m.tone), s);
    if let Some(mini) = m.mini {
        shapes.push(Shape::Icon {
            rect: [(x + w - MINI) * s, (y + (LINE - MINI) / 2.0) * s, MINI * s, MINI * s],
            icon: mini,
            color: pal.text,
            stroke: MINI_STROKE * MINI / ICON_BOX * s,
        });
        let width = w - VALUE_INSET - MINI - TAG_GAP;
        shapes.push(Shape::Text {
            rect: [(x + VALUE_INSET) * s, y * s, width * s, LINE * s],
            runs: vec![value],
            align: Align::Left,
        });
    } else {
        shapes.push(Shape::Pair {
            rect: [(x + VALUE_INSET) * s, y * s, (w - VALUE_INSET) * s, LINE * s],
            value,
            tag: run(&m.tag, pal.tag, s),
            gap: TAG_GAP * s,
            cut_value: m.long,
        });
    }
    if let Some(fraction) = m.bar {
        shapes.push(Shape::Bar {
            rect: [x * s, (y + LINE + BAR_GAP) * s, w * s, (BAR * s).max(1.0)],
            fraction: fraction.clamp(0.0, 1.0),
            track: pal.track,
            fill: pal.bar(m.tone),
        });
    }
}

/// A line of a list at `[x, y, width]`: the time (the tag), then the name (the value).
fn list_line(shapes: &mut Vec<Shape>, m: &Metric, [x, y, w]: [f32; 3], pal: &Palette, s: f32) {
    let rest = if m.tag.is_empty() {
        0.0
    } else {
        shapes.push(Shape::Text {
            rect: [x * s, y * s, TIME * s, LINE * s],
            runs: vec![run(&m.tag, pal.time, s)],
            align: Align::Left,
        });
        TIME + TAG_GAP
    };
    shapes.push(Shape::Text {
        rect: [(x + rest) * s, y * s, (w - rest) * s, LINE * s],
        runs: vec![run(&m.value, pal.value(m.tone), s)],
        align: Align::Left,
    });
}

/// One stroke of an icon, in a box of 24 × 24 units (lines with round caps and joins).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stroke {
    /// An open line through these points.
    Line(&'static [[f32; 2]]),
    /// A closed line through these points.
    Closed(&'static [[f32; 2]]),
    /// A filled polygon through these points (it may be concave, see [`triangles`]).
    Fill(&'static [[f32; 2]]),
    /// A circle: centre and radius.
    Circle([f32; 2], f32),
    /// A rounded rectangle: `[x, y, width, height]` and the corner radius.
    Rect([f32; 4], f32),
}

/// The side of the box [`icon_strokes`] are drawn in.
pub const ICON_BOX: f32 = 24.0;

/// The strokes of an icon (in a box of [`ICON_BOX`] units): the icons of the homepage's info bar,
/// their curves flattened into lines.
#[must_use]
pub const fn icon_strokes(icon: Icon) -> &'static [Stroke] {
    use Stroke::{Circle, Closed, Fill, Line, Rect};
    match icon {
        Icon::Cluster => &[
            Closed(&[[12.0, 2.0], [3.5, 6.2], [1.4, 15.4], [7.3, 22.8], [16.7, 22.8], [22.6, 15.4], [20.5, 6.2]]),
            Circle([12.0, 12.6], 2.6),
            Line(&[[12.0, 6.0], [12.0, 10.0]]),
            Line(&[[12.0, 15.2], [12.0, 19.2]]),
            Line(&[[6.3, 9.8], [9.7, 11.6]]),
            Line(&[[14.3, 13.6], [17.7, 15.4]]),
            Line(&[[6.3, 15.4], [9.7, 13.6]]),
            Line(&[[14.3, 11.6], [17.7, 9.8]]),
        ],
        // The whale's outline, 24 wide and centred.
        Icon::Docker => &[Fill(&[
            [20.66, 4.77],
            [20.23, 4.80],
            [19.83, 4.90],
            [19.45, 5.06],
            [19.11, 5.27],
            [18.80, 5.54],
            [18.54, 5.84],
            [18.32, 6.19],
            [18.16, 6.57],
            [18.06, 6.97],
            [18.03, 7.40],
            [17.99, 6.97],
            [17.89, 6.57],
            [17.73, 6.19],
            [17.52, 5.84],
            [17.26, 5.54],
            [16.95, 5.27],
            [16.61, 5.06],
            [16.23, 4.90],
            [15.82, 4.80],
            [15.40, 4.77],
            [12.06, 4.77],
            [12.06, 6.88],
            [12.10, 7.36],
            [12.21, 7.81],
            [12.39, 8.24],
            [12.63, 8.62],
            [12.92, 8.97],
            [13.27, 9.26],
            [13.65, 9.50],
            [14.07, 9.68],
            [14.53, 9.79],
            [15.00, 9.83],
            [16.67, 9.83],
            [16.67, 11.40],
            [15.05, 11.40],
            [14.31, 11.34],
            [13.61, 11.17],
            [12.96, 10.89],
            [12.36, 10.52],
            [11.82, 10.07],
            [11.37, 9.53],
            [11.00, 8.94],
            [10.72, 8.28],
            [10.55, 7.58],
            [10.49, 6.84],
            [10.49, 4.77],
            [4.28, 4.77],
            [3.59, 4.82],
            [2.93, 4.98],
            [2.31, 5.24],
            [1.75, 5.59],
            [1.25, 6.02],
            [0.83, 6.52],
            [0.48, 7.08],
            [0.22, 7.70],
            [0.06, 8.35],
            [0.00, 9.05],
            [0.00, 14.95],
            [0.06, 15.64],
            [0.22, 16.30],
            [0.48, 16.92],
            [0.83, 17.48],
            [1.25, 17.98],
            [1.75, 18.41],
            [2.31, 18.75],
            [2.93, 19.01],
            [3.59, 19.18],
            [4.28, 19.23],
            [15.05, 19.23],
            [15.75, 19.18],
            [16.41, 19.01],
            [17.02, 18.75],
            [17.58, 18.41],
            [18.08, 17.98],
            [18.51, 17.48],
            [18.86, 16.92],
            [19.12, 16.30],
            [19.28, 15.64],
            [19.34, 14.95],
            [19.34, 9.83],
            [21.05, 9.83],
            [21.53, 9.79],
            [21.98, 9.68],
            [22.40, 9.50],
            [22.79, 9.26],
            [23.13, 8.97],
            [23.43, 8.62],
            [23.67, 8.24],
            [23.85, 7.81],
            [23.96, 7.36],
            [24.00, 6.88],
            [24.00, 4.77],
        ])],
        Icon::Clock => &[Circle([12.0, 12.0], 9.0), Line(&[[12.0, 7.0], [12.0, 12.0], [15.5, 14.0]])],
        Icon::Backup => &[
            Line(&[
                [3.00, 12.00],
                [3.05, 12.98],
                [3.21, 13.94],
                [3.47, 14.89],
                [3.84, 15.80],
                [4.30, 16.66],
                [4.85, 17.47],
                [5.48, 18.22],
                [6.20, 18.89],
                [6.98, 19.48],
                [7.82, 19.98],
                [8.71, 20.39],
                [9.64, 20.69],
                [10.60, 20.90],
                [11.57, 21.00],
                [12.55, 20.99],
                [13.52, 20.88],
                [14.48, 20.66],
                [15.40, 20.34],
                [16.29, 19.92],
                [17.12, 19.41],
                [17.90, 18.81],
                [18.60, 18.13],
                [19.23, 17.37],
                [19.77, 16.56],
                [20.21, 15.69],
                [20.57, 14.77],
                [20.81, 13.83],
                [20.96, 12.86],
                [21.00, 11.88],
                [20.93, 10.90],
                [20.76, 9.94],
                [20.48, 9.00],
                [20.10, 8.09],
                [19.63, 7.24],
                [19.07, 6.44],
                [18.42, 5.70],
                [17.70, 5.04],
                [16.91, 4.46],
                [16.06, 3.97],
                [15.16, 3.58],
                [14.23, 3.29],
                [13.27, 3.10],
                [12.29, 3.01],
                [11.31, 3.03],
                [10.34, 3.16],
                [9.39, 3.40],
                [8.47, 3.73],
                [7.59, 4.16],
                [6.76, 4.69],
                [6.00, 5.30],
            ]),
            Line(&[[3.0, 4.0], [3.0, 8.0], [7.0, 8.0]]),
            Line(&[[12.0, 7.5], [12.0, 12.0], [15.0, 14.0]]),
        ],
        Icon::Pulse => &[Line(&[[2.0, 12.0], [6.0, 12.0], [9.0, 5.0], [13.0, 19.0], [16.0, 12.0], [22.0, 12.0]])],
        Icon::Argo => &[
            Circle([6.0, 6.0], 2.5),
            Circle([18.0, 18.0], 2.5),
            Line(&[
                [6.00, 8.50],
                [6.00, 11.50],
                [6.06, 12.19],
                [6.24, 12.87],
                [6.54, 13.50],
                [6.94, 14.07],
                [7.43, 14.56],
                [8.00, 14.96],
                [8.63, 15.26],
                [9.31, 15.44],
                [10.00, 15.50],
                [15.50, 15.50],
            ]),
            Line(&[
                [18.00, 15.50],
                [18.00, 12.50],
                [17.94, 11.81],
                [17.76, 11.13],
                [17.46, 10.50],
                [17.06, 9.93],
                [16.57, 9.44],
                [16.00, 9.04],
                [15.37, 8.74],
                [14.69, 8.56],
                [14.00, 8.50],
                [8.50, 8.50],
            ]),
        ],
        Icon::Stack => &[
            Closed(&[[12.0, 3.0], [21.0, 7.5], [12.0, 12.0], [3.0, 7.5]]),
            Line(&[[3.0, 12.0], [12.0, 16.5], [21.0, 12.0]]),
            Line(&[[3.0, 16.5], [12.0, 21.0], [21.0, 16.5]]),
        ],
        Icon::Cpu => &[
            Rect([6.0, 6.0, 12.0, 12.0], 1.5),
            Line(&[[9.0, 2.0], [9.0, 5.0]]),
            Line(&[[15.0, 2.0], [15.0, 5.0]]),
            Line(&[[9.0, 19.0], [9.0, 22.0]]),
            Line(&[[15.0, 19.0], [15.0, 22.0]]),
            Line(&[[2.0, 9.0], [5.0, 9.0]]),
            Line(&[[2.0, 15.0], [5.0, 15.0]]),
            Line(&[[19.0, 9.0], [22.0, 9.0]]),
            Line(&[[19.0, 15.0], [22.0, 15.0]]),
        ],
        Icon::Mem => &[
            Rect([2.0, 7.0, 20.0, 10.0], 1.5),
            Line(&[[6.0, 11.0], [6.0, 13.0]]),
            Line(&[[10.0, 11.0], [10.0, 13.0]]),
            Line(&[[14.0, 11.0], [14.0, 13.0]]),
            Line(&[[18.0, 11.0], [18.0, 13.0]]),
        ],
    }
}

/// Triangles that fill a simple polygon (concave allowed, no holes): indices into `points`, by
/// ear clipping. For painters that only fill convex shapes.
#[must_use]
pub fn triangles(points: &[[f32; 2]]) -> Vec<[usize; 3]> {
    let cross = |a: [f32; 2], b: [f32; 2], c: [f32; 2]| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    let n = points.len();
    let area: f32 = (0..n).map(|i| cross([0.0, 0.0], points[i], points[(i + 1) % n])).sum();
    let sign = if area >= 0.0 { 1.0 } else { -1.0 };
    let mut left: Vec<usize> = (0..n).collect();
    let mut out = Vec::with_capacity(n.saturating_sub(2));
    while left.len() > 3 {
        let m = left.len();
        let corner = |i: usize| (points[left[(i + m - 1) % m]], points[left[i]], points[left[(i + 1) % m]]);
        let ear = (0..m).find(|&i| {
            let (a, b, c) = corner(i);
            cross(a, b, c) * sign > 0.0
                && left.iter().all(|&j| {
                    let q = points[j];
                    q == a
                        || q == b
                        || q == c
                        // A point inside or on an edge (a reflex corner touching it) blocks.
                        || !(cross(a, b, q) * sign >= 0.0 && cross(b, c, q) * sign >= 0.0 && cross(c, a, q) * sign >= 0.0)
                })
        });
        // Only collinear points are left: nothing more to fill.
        let Some(i) = ear else { break };
        out.push([left[(i + m - 1) % m], left[i], left[(i + 1) % m]]);
        left.remove(i);
    }
    if left.len() == 3 {
        out.push([left[0], left[1], left[2]]);
    }
    out
}

/// Where a tile of `size` sits in a monitor `area` (`[x, y, width, height]`) for a `position`
/// (fractions of the monitor) and an `anchor` (fractions of the tile): its top left corner in
/// whole pixels, moved inside the monitor where it fits.
#[must_use]
pub fn place(area: [f32; 4], position: [f32; 2], anchor: [f32; 2], size: [f32; 2]) -> [f32; 2] {
    let axis = |i: usize| {
        let p = if position[i].is_finite() { position[i] } else { 0.0 };
        let at = area[i] + area[i + 2] * p - size[i] * anchor[i];
        let (lo, hi) = (area[i], area[i] + area[i + 2] - size[i]);
        (if hi >= lo { at.clamp(lo, hi) } else { lo }).round()
    };
    [axis(0), axis(1)]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metric(bar: bool) -> Metric {
        Metric {
            value: "23 %".into(),
            tag: "/data".into(),
            mini: None,
            tone: Tone::Warn,
            bar: bar.then_some(0.5),
            long: false,
        }
    }

    fn look() -> Look {
        Look { scale: 1.0, color: TEXT, opacity: 1.0 }
    }

    fn view(columns: Vec<Vec<Metric>>) -> TileView {
        TileView { icon: Icon::Pulse, columns, list: false, name: "a".into() }
    }

    fn rules(l: &TileLayout) -> Vec<[f32; 4]> {
        l.shapes.iter().filter_map(|s| if let Shape::Rule { rect, .. } = s { Some(*rect) } else { None }).collect()
    }

    #[test]
    fn tiles_look_like_the_info_bar() {
        let one = layout(&view(vec![vec![metric(true), metric(false)]]), &look());
        let two = layout(&view(vec![vec![metric(true); 2], vec![metric(true); 2]]), &look());
        let three = layout(&view(vec![vec![metric(true); 2], vec![metric(true); 3]]), &look());
        // The icon (20), a gap (12) and a column (104); a second column brings its own gap.
        assert_eq!(one.size, [136.0, 6.0 + 46.0 + 4.0 + 16.0 + 6.0]);
        assert_eq!(two.size, [252.0, one.size[1]], "two rows: equally high, the names line up");
        assert_eq!(three.size[1], one.size[1] + 24.0, "a third row adds a row and a gap");
        // Rules are 24 pixels high and centred on the body, however many rows it has.
        assert_eq!(rules(&two), [[148.0, 17.0, 1.0, 24.0]]);
        assert_eq!(rules(&three), [[148.0, 29.0, 1.0, 24.0]], "three rows: as short, centred");
        // Tiles standing together share the tallest body: the two-row tile is as tall as the
        // three-row one, its figures, icon and rule centred, its name on the same line.
        let body = body_of(&view(vec![vec![metric(true); 2], vec![metric(true); 3]]));
        assert_eq!(body, 70.0);
        let shared = layout_in(&view(vec![vec![metric(true); 2], vec![metric(true); 2]]), &look(), body);
        assert_eq!((shared.size, rules(&shared)), (three.size, rules(&three)));
        let first_bar = |l: &TileLayout| {
            l.shapes.iter().find_map(|s| if let Shape::Bar { rect, .. } = s { Some(rect[1]) } else { None })
        };
        assert_eq!(first_bar(&shared), first_bar(&two).map(|y| y + 12.0), "centred: half a row and gap lower");
        assert_eq!(layout_in(&view(vec![vec![metric(true); 2]]), &look(), 1e9).size[1], 6.0 + 238.0 + 26.0);
        assert_eq!(layout_in(&view(vec![vec![metric(true); 2]]), &look(), f32::NAN).size, one.size);
        assert!(rules(&one).is_empty());
        // Bars of 4 pixels, coloured by the tone; a row without a bar keeps its room.
        let bars: Vec<_> = one
            .shapes
            .iter()
            .filter_map(|s| if let Shape::Bar { rect, fill, .. } = s { Some((*rect, *fill)) } else { None })
            .collect();
        assert_eq!(bars, [([32.0, 24.0, 104.0, 4.0], WARN_BAR)]);
        // Values in yellow, tags at 60 % of the text colour, never bold.
        let pair = one.shapes.iter().find_map(|s| {
            if let Shape::Pair { rect, value, tag, .. } = s { Some((*rect, value.clone(), tag.clone())) } else { None }
        });
        let Some((rect, value, tag)) = pair else { panic!("a value with its tag") };
        assert_eq!(rect, [34.0, 6.0, 102.0, 16.0]);
        assert_eq!((value.color, value.bold, tag.color, tag.size), (WARN, false, TEXT.faded(0.6), 12.0));
        // The name is centred under the whole tile; no card behind it all.
        let name = one.shapes.iter().find_map(|s| match s {
            Shape::Text { rect, align: Align::Center, runs } => Some((*rect, runs[0].text.clone())),
            _ => None,
        });
        assert_eq!(name, Some(([0.0, 56.0, 136.0, 16.0], "a".to_owned())));
        assert_eq!(one.shapes.len(), 1 + 2 + 1 + 1, "icon, two pairs, one bar, the name");
        // Scaled and faded.
        let scaled = layout(&view(vec![vec![metric(true)]]), &Look { scale: 1.5, opacity: 0.5, ..look() });
        assert_eq!(scaled.size, [204.0, 117.0]);
        let tag =
            scaled.shapes.iter().find_map(|s| if let Shape::Pair { tag, .. } = s { Some(tag.clone()) } else { None });
        assert_eq!(tag.map(|t| (t.size, t.color)), Some((18.0, TEXT.faded(0.3))));
    }

    #[test]
    fn small_icons_lists_and_long_values() {
        let cpu = Metric { mini: Some(Icon::Cpu), tag: String::new(), ..metric(true) };
        let l = layout(&view(vec![vec![cpu, Metric { long: true, ..metric(false) }]]), &look());
        let minis: Vec<_> = l
            .shapes
            .iter()
            .filter_map(|s| if let Shape::Icon { rect, icon: Icon::Cpu, .. } = s { Some(*rect) } else { None })
            .collect();
        assert_eq!(minis, [[124.0, 8.0, 12.0, 12.0]], "at the right, centred on the line");
        assert!(l.shapes.iter().any(|s| matches!(s, Shape::Pair { cut_value: true, .. })));
        let jobs = TileView {
            icon: Icon::Clock,
            columns: vec![vec![Metric { value: "renovate".into(), tag: "15:30".into(), ..metric(false) }; 3]],
            list: true,
            name: "Crontab".into(),
        };
        let l = layout(&jobs, &look());
        assert_eq!(l.size, [214.0, (6.0_f32 + 54.4 + 4.0 + 16.0 + 6.0).round()]);
        let times: Vec<_> = l
            .shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Text { rect, runs, .. } if runs[0].text == "15:30" => Some((rect[2], runs[0].color)),
                _ => None,
            })
            .collect();
        assert_eq!(times, [(56.0, TEXT.faded(0.85)); 3]);
        assert!(l.shapes.iter().all(|s| !matches!(s, Shape::Bar { .. })), "lists have no bars");
    }

    #[test]
    fn icons_stay_in_their_box() {
        let inside = |p: [f32; 2]| (0.0..=ICON_BOX).contains(&p[0]) && (0.0..=ICON_BOX).contains(&p[1]);
        for icon in [
            Icon::Cluster,
            Icon::Docker,
            Icon::Clock,
            Icon::Backup,
            Icon::Pulse,
            Icon::Argo,
            Icon::Stack,
            Icon::Cpu,
            Icon::Mem,
        ] {
            assert!(!icon_strokes(icon).is_empty());
            for stroke in icon_strokes(icon) {
                let ok = match *stroke {
                    Stroke::Line(p) | Stroke::Closed(p) | Stroke::Fill(p) => {
                        p.len() >= 2 && p.iter().all(|&q| inside(q))
                    }
                    Stroke::Circle(c, r) => inside([c[0] - r, c[1] - r]) && inside([c[0] + r, c[1] + r]),
                    Stroke::Rect([x, y, w, h], _) => inside([x, y]) && inside([x + w, y + h]),
                };
                assert!(ok, "{icon:?}: {stroke:?}");
            }
        }
    }

    #[test]
    fn concave_shapes_are_cut_into_triangles() {
        let area = |p: &[[f32; 2]], t: &[[usize; 3]]| -> f32 {
            t.iter()
                .map(|&[a, b, c]| {
                    let (a, b, c) = (p[a], p[b], p[c]);
                    ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() / 2.0
                })
                .sum()
        };
        let shoelace = |p: &[[f32; 2]]| -> f32 {
            (0..p.len())
                .map(|i| {
                    let (a, b) = (p[i], p[(i + 1) % p.len()]);
                    a[0] * b[1] - b[0] * a[1]
                })
                .sum::<f32>()
                .abs()
                / 2.0
        };
        // An L, both ways round.
        let mut l = [[0.0, 0.0], [2.0, 0.0], [2.0, 1.0], [1.0, 1.0], [1.0, 2.0], [0.0, 2.0]];
        for _ in 0..2 {
            let t = triangles(&l);
            assert_eq!(t.len(), 4);
            assert!((area(&l, &t) - 3.0).abs() < 1e-4);
            l.reverse();
        }
        // The whale: all of it, nothing twice.
        let Stroke::Fill(whale) = icon_strokes(Icon::Docker)[0] else { panic!("filled") };
        let t = triangles(whale);
        assert!((area(whale, &t) - shoelace(whale)).abs() < 0.01, "{} vs {}", area(whale, &t), shoelace(whale));
    }

    #[test]
    fn tiles_stay_inside_their_monitor() {
        let area = [1920.0, 0.0, 1920.0, 1080.0];
        assert_eq!(place(area, [0.5, 0.5], [0.5, 0.5], [200.0, 100.0]), [2780.0, 490.0]);
        assert_eq!(place(area, [1.0, 0.0], [0.0, 0.0], [200.0, 100.0]), [3640.0, 0.0], "moved inside");
        assert_eq!(place(area, [0.98, 0.05], [1.0, 0.0], [200.0, 100.0]), [3602.0, 54.0]);
        assert_eq!(place([0.0, 0.0, 100.0, 50.0], [0.5, 0.5], [0.0, 0.0], [200.0, 100.0]), [0.0, 0.0], "too large");
    }
}
