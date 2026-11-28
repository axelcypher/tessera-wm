//! The geometry of a tile: a list of [`Shape`]s in pixels, the same for the wallpaper (Direct2D
//! in `tessera-fx`) and the preview of the settings application (egui).
//!
//! Sizes are given at 100 % and multiplied by `scale` (the monitor's DPI scale times the widget's
//! `scale`). A tile is [`TILE_WIDTH`] wide; its height follows the longest column, but is at least
//! that of two lines with bars, so that most tiles placed side by side are equally high and their
//! names line up. Colours follow the dark theme of Tessera's settings: the text `#ededed`, labels
//! `#9a9a9a`, warnings `#d6b25e`, errors `#e07a7a`, bars `#d4d4d4` on a faint track, and a card
//! with a faint edge whose fill is the widget's `color`.

use crate::view::{Icon, Metric, TileView, Tone};

/// The width of a tile at 100 %.
pub const TILE_WIDTH: f32 = 212.0;
/// Space between the edge of the card and its content (left and right).
pub const PAD_X: f32 = 12.0;
const PAD_TOP: f32 = 10.0;
const PAD_BOTTOM: f32 = 9.0;
const HEAD: f32 = 14.0;
const GAP: f32 = 8.0;
const COLUMN_GAP: f32 = 14.0;
const LINE: f32 = 17.0;
const LINE_GAP: f32 = 6.0;
const BAR_GAP: f32 = 3.0;
const BAR: f32 = 3.0;
const NAME: f32 = 16.0;
const RADIUS: f32 = 8.0;
/// Font sizes at 100 %: values, labels, the name, the hint.
const VALUE_PX: f32 = 13.0;
const LABEL_PX: f32 = 11.0;
const NAME_PX: f32 = 12.0;
/// The content is at least as high as two lines with bars.
const MIN_CONTENT: f32 = 2.0 * (LINE + BAR_GAP + BAR) + LINE_GAP;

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

/// The text colour.
pub const TEXT: Rgba = Rgba::rgb(0xed, 0xed, 0xed);
/// Labels and missing values.
pub const MUTED: Rgba = Rgba::rgb(0x9a, 0x9a, 0x9a);
/// Warnings.
pub const WARN: Rgba = Rgba::rgb(0xd6, 0xb2, 0x5e);
/// Errors.
pub const CRITICAL: Rgba = Rgba::rgb(0xe0, 0x7a, 0x7a);
/// The fill of a normal bar.
pub const BAR_FILL: Rgba = Rgba::rgb(0xd4, 0xd4, 0xd4);
/// The track of a bar.
pub const TRACK: Rgba = Rgba([255, 255, 255, 33]);
/// The edge of the card.
pub const EDGE: Rgba = Rgba([255, 255, 255, 23]);

/// The colour of a tone (for text).
#[must_use]
pub const fn tone_color(tone: Tone) -> Rgba {
    match tone {
        Tone::Normal => TEXT,
        Tone::Muted => MUTED,
        Tone::Warn => WARN,
        Tone::Critical => CRITICAL,
    }
}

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
}

/// One thing to draw, in pixels from the tile's top left corner.
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    /// The card: a rounded rectangle with a fill and an edge.
    Card {
        /// `[x, y, width, height]`.
        rect: [f32; 4],
        /// Corner radius.
        radius: f32,
        /// Its fill.
        fill: Rgba,
        /// Its edge (one pixel at 100 %).
        edge: Rgba,
        /// Width of the edge.
        edge_width: f32,
    },
    /// A line of text: runs one after the other on a common baseline, vertically centred in
    /// `rect`, cut off with an ellipsis where it is wider than `rect`.
    Text {
        /// `[x, y, width, height]`.
        rect: [f32; 4],
        /// The pieces.
        runs: Vec<Run>,
        /// Left or right aligned.
        align: Align,
    },
    /// A bar: a track and the filled part from the left.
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
    /// An icon drawn with lines in a square.
    Icon {
        /// `[x, y, width, height]`.
        rect: [f32; 4],
        /// Which.
        icon: Icon,
        /// Line colour.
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
    /// The fill of the card.
    pub fill: Rgba,
    /// The opacity of the whole tile (0–1).
    pub opacity: f32,
}

fn metric_height(m: &Metric) -> f32 {
    if m.bar.is_some() { LINE + BAR_GAP + BAR } else { LINE }
}

fn column_height(column: &[Metric]) -> f32 {
    let lines: f32 = column.iter().map(metric_height).sum();
    lines + LINE_GAP * column.len().saturating_sub(1) as f32
}

/// Lays out `view`.
#[must_use]
pub fn layout(view: &TileView, look: &Look) -> TileLayout {
    let s = if look.scale.is_finite() && look.scale > 0.0 { look.scale } else { 1.0 };
    let o = if look.opacity.is_finite() { look.opacity.clamp(0.0, 1.0) } else { 1.0 };
    let content = view.columns.iter().map(|c| column_height(c)).fold(MIN_CONTENT, f32::max);
    let height = PAD_TOP + HEAD + GAP + content + GAP + NAME + PAD_BOTTOM;
    let (w, h) = ((TILE_WIDTH * s).round(), (height * s).round());
    let mut shapes = vec![Shape::Card {
        rect: [0.0, 0.0, w, h],
        radius: RADIUS * s,
        fill: look.fill.faded(o),
        edge: EDGE.faded(o),
        edge_width: s.max(1.0),
    }];
    let inner = TILE_WIDTH - 2.0 * PAD_X;
    shapes.push(Shape::Icon {
        rect: [PAD_X * s, PAD_TOP * s, HEAD * s, HEAD * s],
        icon: view.icon,
        color: MUTED.faded(o),
        stroke: 1.8 * HEAD / 24.0 * s,
    });
    if let Some((hint, tone)) = &view.hint {
        let x = PAD_X + HEAD + GAP;
        shapes.push(Shape::Text {
            rect: [x * s, PAD_TOP * s, (TILE_WIDTH - PAD_X - x) * s, HEAD * s],
            runs: vec![Run { text: hint.clone(), size: LABEL_PX * s, bold: false, color: tone_color(*tone).faded(o) }],
            align: Align::Right,
        });
    }
    let top = PAD_TOP + HEAD + GAP;
    let n = view.columns.len().max(1) as f32;
    let col_w = (inner - COLUMN_GAP * (n - 1.0)) / n;
    for (i, column) in view.columns.iter().enumerate() {
        let x = PAD_X + i as f32 * (col_w + COLUMN_GAP);
        let mut y = top;
        for m in column {
            let mut runs =
                vec![Run { text: m.value.clone(), size: VALUE_PX * s, bold: true, color: tone_color(m.tone).faded(o) }];
            if !m.label.is_empty() {
                runs.push(Run {
                    text: format!("\u{2002}{}", m.label),
                    size: LABEL_PX * s,
                    bold: false,
                    color: tone_color(m.label_tone).faded(o),
                });
            }
            shapes.push(Shape::Text { rect: [x * s, y * s, col_w * s, LINE * s], runs, align: Align::Left });
            if let Some(fraction) = m.bar {
                let fill = match m.tone {
                    Tone::Warn => WARN,
                    Tone::Critical => CRITICAL,
                    Tone::Normal | Tone::Muted => BAR_FILL,
                };
                shapes.push(Shape::Bar {
                    rect: [x * s, (y + LINE + BAR_GAP) * s, col_w * s, (BAR * s).max(1.0)],
                    fraction: fraction.clamp(0.0, 1.0),
                    track: TRACK.faded(o),
                    fill: fill.faded(o),
                });
            }
            y += metric_height(m) + LINE_GAP;
        }
    }
    shapes.push(Shape::Text {
        rect: [PAD_X * s, (height - PAD_BOTTOM - NAME) * s, inner * s, NAME * s],
        runs: vec![Run { text: view.name.clone(), size: NAME_PX * s, bold: true, color: TEXT.faded(o) }],
        align: Align::Left,
    });
    TileLayout { size: [w, h], shapes }
}

/// One stroke of an icon, in a box of 24 × 24 units (lines with round caps and joins).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stroke {
    /// An open line through these points.
    Line(&'static [[f32; 2]]),
    /// A closed line through these points.
    Closed(&'static [[f32; 2]]),
    /// A circle: centre and radius.
    Circle([f32; 2], f32),
    /// A rounded rectangle: `[x, y, width, height]` and the corner radius.
    Rect([f32; 4], f32),
    /// A quadratic curve: start, control point, end.
    Curve([f32; 2], [f32; 2], [f32; 2]),
}

/// The side of the box [`icon_strokes`] are drawn in.
pub const ICON_BOX: f32 = 24.0;

/// The strokes of an icon (in a box of [`ICON_BOX`] units).
#[must_use]
pub const fn icon_strokes(icon: Icon) -> &'static [Stroke] {
    use Stroke::{Circle, Closed, Curve, Line, Rect};
    match icon {
        Icon::Cluster => &[
            Closed(&[[12.0, 2.0], [20.7, 7.0], [20.7, 17.0], [12.0, 22.0], [3.3, 17.0], [3.3, 7.0]]),
            Circle([12.0, 12.0], 3.0),
        ],
        Icon::Server => &[
            Rect([3.0, 3.0, 18.0, 7.0], 2.0),
            Rect([3.0, 14.0, 18.0, 7.0], 2.0),
            Line(&[[7.0, 6.5], [7.01, 6.5]]),
            Line(&[[7.0, 17.5], [7.01, 17.5]]),
        ],
        Icon::Clock => &[Circle([12.0, 12.0], 9.5), Line(&[[12.0, 6.5], [12.0, 12.0], [15.5, 14.0]])],
        Icon::Archive => {
            &[Rect([2.5, 3.5, 19.0, 5.0], 1.0), Rect([4.5, 8.5, 15.0, 12.0], 1.5), Line(&[[10.0, 12.5], [14.0, 12.5]])]
        }
        Icon::Pulse => &[Line(&[[2.0, 12.0], [6.0, 12.0], [9.0, 4.0], [15.0, 20.0], [18.0, 12.0], [22.0, 12.0]])],
        Icon::Branch => &[
            Line(&[[6.0, 3.5], [6.0, 15.0]]),
            Circle([18.0, 6.0], 2.5),
            Circle([6.0, 18.0], 2.5),
            Curve([18.0, 8.5], [18.0, 15.5], [8.5, 17.5]),
        ],
        Icon::Stack => &[
            Closed(&[[12.0, 2.5], [21.0, 7.0], [12.0, 11.5], [3.0, 7.0]]),
            Line(&[[3.0, 12.0], [12.0, 16.5], [21.0, 12.0]]),
            Line(&[[3.0, 17.0], [12.0, 21.5], [21.0, 17.0]]),
        ],
    }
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
    use crate::view::Tone;

    fn metric(bar: bool) -> Metric {
        Metric {
            value: "23 %".into(),
            label: "CPU".into(),
            tone: Tone::Warn,
            label_tone: Tone::Muted,
            bar: bar.then_some(0.5),
        }
    }

    #[test]
    fn tiles_are_equally_high_unless_a_column_is_longer() {
        let look = Look { scale: 1.0, fill: Rgba([22, 22, 22, 199]), opacity: 1.0 };
        let short = TileView { icon: Icon::Pulse, hint: None, columns: vec![vec![metric(false)]], name: "a".into() };
        let two = TileView { columns: vec![vec![metric(true), metric(true)]], ..short.clone() };
        let four = TileView { columns: vec![vec![metric(true)], vec![metric(true); 4]], ..short.clone() };
        let (a, b, c) = (layout(&short, &look), layout(&two, &look), layout(&four, &look));
        assert_eq!(a.size, b.size, "a short tile is as high as one with two bars");
        assert_eq!(a.size[0], TILE_WIDTH);
        assert!(c.size[1] > b.size[1]);
        let scaled = layout(&two, &Look { scale: 1.5, ..look });
        assert_eq!(scaled.size, [(TILE_WIDTH * 1.5).round(), (b.size[1] * 1.5).round()]);
        // The bar takes the tone's colour; the opacity fades everything.
        let faded = layout(&two, &Look { opacity: 0.5, ..look });
        let bars: Vec<_> = faded
            .shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Bar { fill, fraction, .. } => Some((*fill, *fraction)),
                _ => None,
            })
            .collect();
        assert_eq!(bars, [(WARN.faded(0.5), 0.5), (WARN.faded(0.5), 0.5)]);
        // Two columns share the width.
        let texts: Vec<f32> = c
            .shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Text { rect, align: Align::Left, .. } => Some(rect[0]),
                _ => None,
            })
            .collect();
        assert!(texts.contains(&PAD_X) && texts.iter().any(|x| *x > TILE_WIDTH / 2.0));
    }

    #[test]
    fn icons_stay_in_their_box() {
        let inside = |p: [f32; 2]| (0.0..=ICON_BOX).contains(&p[0]) && (0.0..=ICON_BOX).contains(&p[1]);
        for icon in [Icon::Cluster, Icon::Server, Icon::Clock, Icon::Archive, Icon::Pulse, Icon::Branch, Icon::Stack] {
            assert!(!icon_strokes(icon).is_empty());
            for stroke in icon_strokes(icon) {
                let ok = match *stroke {
                    Stroke::Line(p) | Stroke::Closed(p) => p.len() >= 2 && p.iter().all(|&q| inside(q)),
                    Stroke::Circle(c, r) => inside([c[0] - r, c[1] - r]) && inside([c[0] + r, c[1] + r]),
                    Stroke::Rect([x, y, w, h], _) => inside([x, y]) && inside([x + w, y + h]),
                    Stroke::Curve(a, b, c) => inside(a) && inside(b) && inside(c),
                };
                assert!(ok, "{icon:?}: {stroke:?}");
            }
        }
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
