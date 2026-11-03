//! What one frame of a bar looks like, as a list of drawing operations in DIPs.
//!
//! The Windows renderer executes the operations with Direct2D; deciding *what* to draw (colours
//! per [`Tone`], widget "pills", the focused-workspace highlight, the border, text boxes and
//! trimming) happens here so that it is covered by unit tests.
//!
//! Draw order: bar background, bar border, widget backgrounds (the hover colour while the mouse
//! is over a widget), widget borders, highlights of active cells, text and program icons.
//! Rectangles are snapped to the physical pixel grid so that edges stay crisp at fractional
//! scale factors.
//!
//! A taskbar button with several windows is drawn as a stack: up to two fainter copies of the
//! icon peek out behind it, offset up and to the right.

use tessera_config::BarConfig;
use tessera_config::bar::WidgetConfig;
use tessera_core::Color;

use crate::layout::CellBox;
use crate::model::BarModel;
use crate::widget::{CellImage, Tone};

/// A rectangle in DIPs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RectF {
    /// Left edge.
    pub x: f32,
    /// Top edge.
    pub y: f32,
    /// Width (never negative).
    pub width: f32,
    /// Height (never negative).
    pub height: f32,
}

impl RectF {
    /// Creates a rectangle; negative or non-finite sizes become zero.
    #[must_use]
    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        let clean = |v: f32| if v.is_finite() { v.max(0.0) } else { 0.0 };
        let finite = |v: f32| if v.is_finite() { v } else { 0.0 };
        Self { x: finite(x), y: finite(y), width: clean(width), height: clean(height) }
    }

    /// Right edge.
    #[must_use]
    pub fn right(&self) -> f32 {
        self.x + self.width
    }

    /// Bottom edge.
    #[must_use]
    pub fn bottom(&self) -> f32 {
        self.y + self.height
    }

    /// Shrinks the rectangle by `dx` on the left and right and `dy` at the top and bottom.
    #[must_use]
    pub fn inset(&self, dx: f32, dy: f32) -> Self {
        let dx = dx.min(self.width / 2.0);
        let dy = dy.min(self.height / 2.0);
        Self::new(self.x + dx, self.y + dy, self.width - 2.0 * dx, self.height - 2.0 * dy)
    }

    /// Snaps the edges to the physical pixel grid of `scale` (physical pixels per DIP).
    #[must_use]
    pub fn snapped(&self, scale: f32) -> Self {
        if !scale.is_finite() || scale <= 0.0 {
            return *self;
        }
        let snap = |v: f32| (v * scale).round() / scale;
        let (l, t, r, b) = (snap(self.x), snap(self.y), snap(self.right()), snap(self.bottom()));
        Self::new(l, t, r - l, b - t)
    }

    /// Whether the rectangle covers no area.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.width <= 0.0 || self.height <= 0.0
    }
}

/// One drawing operation.
#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    /// Fill a rounded rectangle.
    Fill {
        /// Area.
        rect: RectF,
        /// Corner radius.
        radius: f32,
        /// Colour (straight alpha).
        color: Color,
    },
    /// Stroke the outline of a rounded rectangle; the stroke is centred on the outline.
    Stroke {
        /// Outline.
        rect: RectF,
        /// Corner radius.
        radius: f32,
        /// Stroke width.
        width: f32,
        /// Colour (straight alpha).
        color: Color,
    },
    /// Draw the text of a cell, clipped to `rect` and vertically centred in it.
    Text {
        /// Index of the widget in the [`BarModel`].
        widget: usize,
        /// Index of the cell in the widget's view.
        cell: usize,
        /// Text box (the cell's box without the widget padding).
        rect: RectF,
        /// Text colour (straight alpha).
        color: Color,
        /// The text does not fit and is trimmed with an ellipsis.
        trim: bool,
    },
    /// Draw a short text (popups), clipped to `rect`, vertically centred and aligned
    /// horizontally as given.
    Label {
        /// Text box.
        rect: RectF,
        /// The text.
        text: String,
        /// Text colour (straight alpha).
        color: Color,
        /// Font size.
        size: f32,
        /// Bold text.
        bold: bool,
        /// Drawn with the icon font.
        icon: bool,
        /// Horizontal alignment.
        align: Align,
    },
    /// Draw a program icon into `rect`; while the icon is not available, the cell's text (a
    /// placeholder glyph) is drawn in its place.
    Image {
        /// Index of the widget in the [`BarModel`].
        widget: usize,
        /// Index of the cell in the widget's view.
        cell: usize,
        /// [`CellImage::key`] of the icon.
        key: String,
        /// Where the icon goes (its size in DIPs).
        rect: RectF,
        /// The cell's box without the widget padding (the placeholder glyph is centred
        /// vertically in it, starting at `rect.x`).
        area: RectF,
        /// Opacity (0–1).
        opacity: f32,
        /// Colour of the placeholder glyph (straight alpha).
        color: Color,
    },
}

/// Offset of each copy behind a stacked taskbar button (DIPs).
pub const STACK_OFFSET: f32 = 3.0;
/// Most copies drawn behind a stacked taskbar button.
pub const STACK_LAYERS: u8 = 2;
/// Opacity of the copies behind a stacked button, relative to the button.
const STACK_OPACITY: f32 = 0.45;
/// Opacity of a button whose windows are all minimized.
const MUTED_OPACITY: f32 = 0.55;

/// The copies drawn behind a button for `windows` windows.
fn stack_layers(windows: u8) -> u8 {
    windows.saturating_sub(1).min(STACK_LAYERS)
}

/// The width of an image cell's content (the icon and its stack) in DIPs.
#[must_use]
pub fn image_width(image: &CellImage) -> f32 {
    #[allow(clippy::cast_precision_loss)]
    let size = image.size.min(1_000) as f32;
    size + STACK_OFFSET * f32::from(stack_layers(image.windows))
}

/// Horizontal alignment of a [`Op::Label`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Align {
    /// Left.
    Leading,
    /// Centred.
    Center,
    /// Right.
    Trailing,
}

/// The text colour of a cell.
#[must_use]
pub fn tone_color(bar: &BarConfig, widget: &WidgetConfig, tone: Tone) -> Color {
    match tone {
        Tone::Normal => widget.foreground.unwrap_or(bar.foreground),
        Tone::Muted => bar.muted,
        Tone::Warning => bar.warning_color,
        Tone::Critical => bar.critical_color,
        Tone::Active => bar.accent,
    }
}

/// Whether a colour is dark (perceived brightness below one half). A dark bar background asks
/// for the dark variant of the system backdrop.
#[must_use]
pub fn is_dark(c: Color) -> bool {
    let [r, g, b, _] = c.to_f32();
    0.2126 * r + 0.7152 * g + 0.0722 * b < 0.5
}

/// Opacity of the highlight behind an active cell (relative to the accent's own alpha).
const HIGHLIGHT_ALPHA: f32 = 0.22;

/// The highlight colour behind active cells (the focused workspace).
#[must_use]
pub fn highlight_color(accent: Color) -> Color {
    // The product is in 0..=255; the cast cannot truncate.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let a = (f32::from(accent.a) * HIGHLIGHT_ALPHA).round() as u8;
    Color { a, ..accent }
}

/// Vertical inset of widget backgrounds and highlights for a bar of `height` DIPs.
#[must_use]
pub fn pill_inset(height: f32, border_width: f32) -> f32 {
    let height = if height.is_finite() { height.max(0.0) } else { 0.0 };
    let border = if border_width.is_finite() { border_width.max(0.0) } else { 0.0 };
    (height * 0.15).round().clamp(2.0, 8.0).max(border).min(height / 2.0)
}

/// Natural and minimum width of a cell whose text is `text_width` DIPs wide. Shrinkable cells
/// may be truncated to about three characters (plus padding); others keep their natural width.
#[must_use]
pub fn cell_widths(text_width: f32, padding: f32, font_size: f32, shrinkable: bool) -> (f32, f32) {
    let clean = |v: f32| if v.is_finite() { v.max(0.0) } else { 0.0 };
    let natural = clean(text_width) + 2.0 * clean(padding);
    let min = if shrinkable { (2.0 * clean(padding) + 3.0 * clean(font_size)).min(natural) } else { natural };
    (natural, min)
}

fn radius(r: f32, rect: &RectF) -> f32 {
    let r = if r.is_finite() { r.max(0.0) } else { 0.0 };
    r.min(rect.width / 2.0).min(rect.height / 2.0)
}

fn clean(v: f32) -> f32 {
    if v.is_finite() { v.max(0.0) } else { 0.0 }
}

/// The look of one widget: its own options, else the bar's defaults.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WidgetStyle {
    /// Horizontal padding inside each cell.
    pub padding: f32,
    /// Corner radius of the background, the border and the highlight.
    pub radius: f32,
    /// Background ("pill") colour.
    pub background: Option<Color>,
    /// Background while the mouse is over the widget.
    pub hover_background: Option<Color>,
    /// Border width (0: none).
    pub border_width: f32,
    /// Border colour.
    pub border_color: Color,
    /// Text size.
    pub font_size: f32,
}

/// Resolves the style of a widget.
#[must_use]
pub fn widget_style(bar: &BarConfig, w: &WidgetConfig) -> WidgetStyle {
    WidgetStyle {
        padding: clean(w.padding.unwrap_or(bar.widget_padding)),
        radius: clean(w.corner_radius.unwrap_or(bar.widget_corner_radius)),
        background: w.background.or(bar.widget_background).filter(|c| c.a > 0),
        hover_background: w.hover_background.or(bar.widget_hover_background).filter(|c| c.a > 0),
        border_width: clean(w.border_width.unwrap_or(0.0)),
        border_color: w.border_color.unwrap_or(bar.border_color),
        font_size: clean(w.font_size.unwrap_or(bar.font_size)),
    }
}

/// Builds the operations for one frame of a bar of `width × height` DIPs. `boxes` is the result
/// of [`crate::layout::arrange`] for the model's current views; `scale` is the number of
/// physical pixels per DIP; `hovered` is the widget under the mouse.
#[must_use]
pub fn build(
    bar: &BarConfig,
    model: &BarModel,
    boxes: &[CellBox],
    width: f32,
    height: f32,
    scale: f32,
    hovered: Option<usize>,
) -> Vec<Op> {
    let mut ops = Vec::with_capacity(boxes.len() * 2 + 2);
    let frame = RectF::new(0.0, 0.0, width, height);
    if frame.is_empty() {
        return ops;
    }
    if bar.background.a > 0 {
        ops.push(Op::Fill { rect: frame, radius: radius(bar.corner_radius, &frame), color: bar.background });
    }
    let border = if bar.border_width.is_finite() { bar.border_width.max(0.0) } else { 0.0 };
    if border > 0.0 && bar.border_color.a > 0 {
        let outline = frame.inset(border / 2.0, border / 2.0);
        ops.push(Op::Stroke {
            rect: outline,
            radius: radius(bar.corner_radius - border / 2.0, &outline),
            width: border,
            color: bar.border_color,
        });
    }

    let widgets = model.widgets();
    let styles: Vec<WidgetStyle> = widgets.iter().map(|w| widget_style(bar, w.config())).collect();
    let inset = pill_inset(frame.height, border);
    // Widget backgrounds and borders span all visible cells of the widget.
    for (wi, style) in styles.iter().enumerate() {
        let hover = style.hover_background.filter(|_| hovered == Some(wi));
        let border = (style.border_width > 0.0 && style.border_color.a > 0).then_some(style.border_width);
        if hover.is_none() && style.background.is_none() && border.is_none() {
            continue;
        }
        let mut cells = boxes.iter().filter(|b| b.widget == wi);
        let Some(first) = cells.next() else { continue };
        let (left, right) = cells.fold((first.x, first.right()), |(l, r), b| (l.min(b.x), r.max(b.right())));
        let rect = RectF::new(left, 0.0, right - left, frame.height).inset(0.0, inset).snapped(scale);
        if rect.is_empty() {
            continue;
        }
        if let Some(color) = hover.or(style.background) {
            ops.push(Op::Fill { rect, radius: radius(style.radius, &rect), color });
        }
        if let Some(width) = border {
            let outline = rect.inset(width / 2.0, width / 2.0);
            ops.push(Op::Stroke {
                rect: outline,
                radius: radius(style.radius - width / 2.0, &outline),
                width,
                color: style.border_color,
            });
        }
    }
    // Highlight of active cells (the focused workspace).
    let highlight = highlight_color(bar.accent);
    for b in boxes {
        let active =
            widgets.get(b.widget).and_then(|w| w.view().cells.get(b.cell)).is_some_and(|c| c.tone == Tone::Active);
        if active && highlight.a > 0 {
            let rect = RectF::new(b.x, 0.0, b.width, frame.height).inset(0.0, inset).snapped(scale);
            let r = styles.get(b.widget).map_or(bar.widget_corner_radius, |s| s.radius);
            if !rect.is_empty() {
                ops.push(Op::Fill { rect, radius: radius(r, &rect), color: highlight });
            }
        }
    }
    // Text and icons.
    for b in boxes {
        let Some(widget) = widgets.get(b.widget) else { continue };
        let Some(cell) = widget.view().cells.get(b.cell) else { continue };
        let padding = styles.get(b.widget).map_or(0.0, |s| s.padding);
        let rect = RectF::new(b.x, 0.0, b.width, frame.height).inset(padding, 0.0);
        if rect.is_empty() {
            continue;
        }
        let color = tone_color(bar, widget.config(), cell.tone);
        match &cell.image {
            Some(image) => push_icon(&mut ops, (b.widget, b.cell), image, rect, cell.tone, color, scale),
            None => ops.push(Op::Text { widget: b.widget, cell: b.cell, rect, color, trim: b.truncated }),
        }
    }
    ops
}

/// The icon of a taskbar button, centred in `area`, with its stack behind it.
fn push_icon(
    ops: &mut Vec<Op>,
    (widget, cell): (usize, usize),
    image: &CellImage,
    area: RectF,
    tone: Tone,
    color: Color,
    scale: f32,
) {
    let layers = stack_layers(image.windows);
    let width = image_width(image);
    let size = width - STACK_OFFSET * f32::from(layers);
    let extra = width - size;
    // The stack is centred as a whole: the front icon sits lower left, the copies upper right.
    let x = area.x + (area.width - width) / 2.0;
    let y = area.y + (area.height - size) / 2.0 + extra / 2.0;
    let opacity = if tone == Tone::Muted { MUTED_OPACITY } else { 1.0 };
    for layer in (0..=layers).rev() {
        let offset = STACK_OFFSET * f32::from(layer);
        let rect = RectF::new(x + offset, y - offset, size, size).snapped(scale);
        let opacity = if layer == 0 { opacity } else { opacity * STACK_OPACITY };
        ops.push(Op::Image { widget, cell, key: image.key.clone(), rect, area, opacity, color });
    }
}

#[cfg(test)]
mod tests {
    use chrono::{FixedOffset, TimeZone};
    use tessera_config::bar::WidgetKind;

    use super::*;
    use crate::layout::{LayoutParams, arrange};
    use crate::sources::{KindSet, SystemValues};
    use crate::widget::Context;
    use crate::workspaces::tests::state;

    fn model(bar: &BarConfig, values: &SystemValues, monitor: &str) -> BarModel {
        let s = state();
        let ctx = Context {
            values,
            state: Some(&s),
            monitor: crate::workspaces::find_monitor(&s, monitor),
            now: FixedOffset::east_opt(0).unwrap().with_ymd_and_hms(2026, 1, 1, 12, 0, 0).unwrap(),
            layout_cycle: &[],
            offline: false,
        };
        let (mut m, _) = BarModel::new(bar);
        m.refresh(&ctx, KindSet::ALL);
        m
    }

    fn boxes(m: &BarModel, width: f32) -> Vec<CellBox> {
        let items = m.layout_items(|_, _| (40.0, 40.0));
        arrange(&items, &LayoutParams { width, padding: 8.0, spacing: 6.0 })
    }

    fn texts(ops: &[Op]) -> Vec<(usize, usize, RectF, Color, bool)> {
        ops.iter()
            .filter_map(|o| match o {
                Op::Text { widget, cell, rect, color, trim } => Some((*widget, *cell, *rect, *color, *trim)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn background_border_and_text() {
        let bar = BarConfig {
            left: vec!["cpu".into()],
            center: vec![],
            right: vec![],
            border_width: 2.0,
            corner_radius: 100.0,
            ..BarConfig::default()
        };
        let values = SystemValues { cpu: Some(42.0), ..SystemValues::default() };
        let m = model(&bar, &values, "MON-A");
        let b = boxes(&m, 500.0);
        let ops = build(&bar, &m, &b, 500.0, 32.0, 1.0, None);
        assert_eq!(
            ops[0],
            Op::Fill { rect: RectF::new(0.0, 0.0, 500.0, 32.0), radius: 16.0, color: bar.background },
            "the radius is clamped to half the height"
        );
        assert_eq!(
            ops[1],
            Op::Stroke { rect: RectF::new(1.0, 1.0, 498.0, 30.0), radius: 15.0, width: 2.0, color: bar.border_color }
        );
        let t = texts(&ops);
        assert_eq!(t.len(), 1);
        let (w, c, rect, color, trim) = t[0];
        assert_eq!((w, c, color, trim), (0, 0, bar.foreground, false));
        assert_eq!(rect, RectF::new(8.0 + bar.widget_padding, 0.0, 40.0 - 2.0 * bar.widget_padding, 32.0));
    }

    #[test]
    fn transparent_bar_draws_no_background() {
        let bar = BarConfig {
            left: vec![],
            center: vec![],
            right: vec![],
            background: Color::TRANSPARENT,
            ..BarConfig::default()
        };
        let m = model(&bar, &SystemValues::default(), "MON-A");
        assert!(build(&bar, &m, &[], 300.0, 30.0, 1.0, None).is_empty());
        assert!(build(&bar, &m, &[], 0.0, 30.0, 1.0, None).is_empty(), "empty frame");
    }

    #[test]
    fn widget_pills_span_all_cells_and_active_cells_are_highlighted() {
        let bar = BarConfig {
            left: vec!["workspaces".into()],
            center: vec![],
            right: vec![],
            widget_background: Some(Color::rgb(10, 20, 30)),
            ..BarConfig::default()
        };
        let m = model(&bar, &SystemValues::default(), "MON-A");
        let b = boxes(&m, 800.0);
        assert_eq!(b.len(), 3, "three workspaces");
        let ops = build(&bar, &m, &b, 800.0, 32.0, 1.0, None);
        let fills: Vec<&Op> = ops.iter().filter(|o| matches!(o, Op::Fill { .. })).collect();
        // Bar background, one pill for the widget, one highlight for the focused workspace.
        assert_eq!(fills.len(), 3);
        let inset = pill_inset(32.0, 0.0);
        assert_eq!(inset, 5.0);
        let Op::Fill { rect, color, .. } = fills[1] else { unreachable!() };
        assert_eq!(*color, Color::rgb(10, 20, 30));
        assert_eq!(*rect, RectF::new(b[0].x, inset, b[2].right() - b[0].x, 32.0 - 2.0 * inset));
        let Op::Fill { rect, color, .. } = fills[2] else { unreachable!() };
        assert_eq!(*color, highlight_color(bar.accent));
        assert_eq!(rect.x, b[1].x, "workspace 'web' is focused");
        // Text colours follow the tones: normal, active (accent), muted (empty workspace).
        let colors: Vec<Color> = texts(&ops).into_iter().map(|t| t.3).collect();
        assert_eq!(colors, [bar.foreground, bar.accent, bar.muted]);
    }

    #[test]
    fn tone_colours_and_overrides() {
        let bar = BarConfig::default();
        let plain = WidgetConfig::default();
        let custom = WidgetConfig { foreground: Some(Color::rgb(1, 2, 3)), ..Default::default() };
        assert_eq!(tone_color(&bar, &plain, Tone::Normal), bar.foreground);
        assert_eq!(tone_color(&bar, &custom, Tone::Normal), Color::rgb(1, 2, 3));
        assert_eq!(tone_color(&bar, &custom, Tone::Warning), bar.warning_color, "states win over the override");
        assert_eq!(tone_color(&bar, &custom, Tone::Critical), bar.critical_color);
        assert_eq!(tone_color(&bar, &custom, Tone::Muted), bar.muted);
        assert_eq!(tone_color(&bar, &custom, Tone::Active), bar.accent);
        assert_eq!(highlight_color(Color::rgba(1, 2, 3, 200)), Color::rgba(1, 2, 3, 44));
        assert_eq!(highlight_color(Color::TRANSPARENT).a, 0);
        assert!(is_dark(BarConfig::default().background));
        assert!(!is_dark(Color::rgb(0xef, 0xf1, 0xf5)));
        assert!(is_dark(Color::BLACK) && !is_dark(Color::WHITE));
    }

    #[test]
    fn widget_background_override_and_trimmed_text() {
        let mut bar = BarConfig { left: vec!["title".into()], center: vec![], right: vec![], ..BarConfig::default() };
        bar.widgets.insert(
            "title".into(),
            WidgetConfig { kind: Some(WidgetKind::Title), background: Some(Color::rgb(9, 9, 9)), ..Default::default() },
        );
        let mut s = state();
        s.focused_window = Some(crate::workspaces::tests::window(1, "A long title"));
        let values = SystemValues::default();
        let ctx = Context {
            values: &values,
            state: Some(&s),
            monitor: crate::workspaces::find_monitor(&s, "MON-A"),
            now: FixedOffset::east_opt(0).unwrap().with_ymd_and_hms(2026, 1, 1, 12, 0, 0).unwrap(),
            layout_cycle: &[],
            offline: false,
        };
        let (mut m, _) = BarModel::new(&bar);
        m.refresh(&ctx, KindSet::ALL);
        let items = m.layout_items(|_, _| (400.0, 60.0));
        let b = arrange(&items, &LayoutParams { width: 200.0, padding: 8.0, spacing: 6.0 });
        assert!(b[0].truncated);
        let ops = build(&bar, &m, &b, 200.0, 32.0, 1.0, None);
        assert!(ops.iter().any(|o| matches!(o, Op::Fill { color, .. } if *color == Color::rgb(9, 9, 9))));
        assert!(texts(&ops)[0].4, "the text is trimmed");
    }

    #[test]
    fn per_widget_style_and_hover() {
        let mut bar = BarConfig {
            left: vec!["cpu".into(), "memory".into()],
            center: vec![],
            right: vec![],
            background: Color::TRANSPARENT,
            widget_hover_background: Some(Color::rgb(50, 50, 50)),
            ..BarConfig::default()
        };
        bar.widgets.insert(
            "cpu".into(),
            WidgetConfig {
                padding: Some(2.0),
                corner_radius: Some(3.0),
                border_width: Some(2.0),
                border_color: Some(Color::rgb(1, 1, 1)),
                hover_background: Some(Color::rgb(9, 9, 9)),
                ..Default::default()
            },
        );
        let values = SystemValues {
            cpu: Some(5.0),
            memory: Some(crate::metrics::MemoryInfo { total: 2, available: 1 }),
            ..SystemValues::default()
        };
        let m = model(&bar, &values, "MON-A");
        let b = boxes(&m, 500.0);
        let style = widget_style(&bar, m.widgets()[0].config());
        assert_eq!((style.padding, style.radius, style.border_width), (2.0, 3.0, 2.0));
        assert_eq!(widget_style(&bar, m.widgets()[1].config()).padding, bar.widget_padding);
        // Not hovered: only the border of the cpu widget; text inset by its own padding.
        let ops = build(&bar, &m, &b, 500.0, 32.0, 1.0, None);
        assert!(matches!(ops[0], Op::Stroke { width: 2.0, radius: 2.0, color, .. } if color == Color::rgb(1, 1, 1)));
        assert_eq!(texts(&ops)[0].2.x, b[0].x + 2.0);
        assert_eq!(texts(&ops)[1].2.x, b[1].x + bar.widget_padding);
        // Hovering the cpu widget fills it with its own hover colour (below the border).
        let ops = build(&bar, &m, &b, 500.0, 32.0, 1.0, Some(0));
        assert!(matches!(ops[0], Op::Fill { color, radius: 3.0, .. } if color == Color::rgb(9, 9, 9)));
        assert!(matches!(ops[1], Op::Stroke { .. }));
        // Hovering the memory widget uses the bar's hover colour.
        let ops = build(&bar, &m, &b, 500.0, 32.0, 1.0, Some(1));
        assert!(ops.iter().any(|o| matches!(o, Op::Fill { color, .. } if *color == Color::rgb(50, 50, 50))));
    }

    #[test]
    fn geometry_helpers() {
        let r = RectF::new(0.3, 0.3, 10.0, 10.0).snapped(1.25);
        assert_eq!((r.x, r.y, r.right()), (0.0, 0.0, 10.4));
        assert_eq!(RectF::new(1.0, 1.0, 10.0, 10.0).snapped(0.0), RectF::new(1.0, 1.0, 10.0, 10.0));
        assert!(RectF::new(0.0, 0.0, -5.0, f32::NAN).is_empty());
        assert_eq!(RectF::new(0.0, 0.0, 10.0, 4.0).inset(20.0, 20.0), RectF::new(5.0, 2.0, 0.0, 0.0));
        assert_eq!(pill_inset(16.0, 0.0), 2.0);
        assert_eq!(pill_inset(100.0, 0.0), 8.0);
        assert_eq!(pill_inset(32.0, 6.0), 6.0, "pills stay inside the border");
        assert_eq!(pill_inset(2.0, 0.0), 1.0, "never more than half the height");
        assert_eq!(cell_widths(100.0, 8.0, 13.0, false), (116.0, 116.0));
        assert_eq!(cell_widths(100.0, 8.0, 13.0, true), (116.0, 55.0));
        assert_eq!(cell_widths(10.0, 8.0, 13.0, true), (26.0, 26.0), "never above the natural width");
        assert_eq!(cell_widths(f32::NAN, -1.0, 13.0, true), (0.0, 0.0));
    }

    /// Taskbar buttons are icons: a stack for several windows, dimmed when all are minimized,
    /// highlighted for the program in front, and no text.
    #[test]
    fn taskbar_buttons_are_stacked_icons() {
        use crate::taskbar::{TaskList, TaskWindow};
        let bar = BarConfig { left: vec!["taskbar".into()], center: vec![], right: vec![], ..BarConfig::default() };
        let w = |id: u64, exe: &str, minimized: bool| TaskWindow {
            id,
            exe: exe.into(),
            minimized,
            rect: tessera_core::Rect::new(10, 10, 100, 100),
            ..TaskWindow::default()
        };
        let tasks = TaskList {
            windows: vec![
                w(1, "a.exe", false),
                w(2, "a.exe", false),
                w(3, "a.exe", false),
                w(4, "a.exe", false),
                w(5, "b.exe", true),
                w(6, "c.exe", false),
            ],
            foreground: Some(6),
        };
        let values = SystemValues { tasks: Some(tasks), ..SystemValues::default() };
        let m = model(&bar, &values, "MON-A");
        let cells = &m.widgets()[0].view().cells;
        assert_eq!(cells.len(), 3);
        let a = cells[0].image.as_ref().unwrap();
        assert_eq!((image_width(a), image_width(cells[1].image.as_ref().unwrap())), (16.0 + 2.0 * STACK_OFFSET, 16.0));
        let b = boxes(&m, 500.0);
        let ops = build(&bar, &m, &b, 500.0, 32.0, 1.0, None);
        assert!(texts(&ops).is_empty(), "no text for icon cells");
        let images: Vec<(usize, RectF, f32)> = ops
            .iter()
            .filter_map(|o| match o {
                Op::Image { cell, rect, opacity, key, .. } => {
                    assert_eq!(*key, m.widgets()[0].view().cells[*cell].image.as_ref().unwrap().key);
                    Some((*cell, *rect, *opacity))
                }
                _ => None,
            })
            .collect();
        // Four windows: two copies behind (drawn first), up and to the right of the icon.
        assert_eq!(images.iter().filter(|i| i.0 == 0).count(), 3);
        let (front, back) = (images[2].1, images[0].1);
        assert_eq!((back.x - front.x, front.y - back.y), (2.0 * STACK_OFFSET, 2.0 * STACK_OFFSET));
        assert_eq!((front.width, front.height), (16.0, 16.0));
        assert!(images[0].2 < 1.0 && images[2].2 == 1.0, "{images:?}");
        // The stack is centred in the cell (40 wide in this test, padding 8).
        let inner = RectF::new(b[0].x, 0.0, b[0].width, 32.0).inset(bar.widget_padding, 0.0);
        assert!((front.x - (inner.x + (inner.width - image_width(a)) / 2.0)).abs() <= 1.0, "{front:?} {inner:?}");
        // Only minimized windows: dimmed; one window: no stack.
        let dimmed: Vec<f32> = images.iter().filter(|i| i.0 == 1).map(|i| i.2).collect();
        assert_eq!(dimmed, [MUTED_OPACITY]);
        // The program in front is highlighted like the focused workspace.
        let highlight = highlight_color(bar.accent);
        assert!(
            ops.iter()
                .any(|o| matches!(o, Op::Fill { rect, color, .. } if *color == highlight && rect.x >= b[2].x - 1.0))
        );
    }
}
