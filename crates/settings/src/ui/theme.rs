//! The look of the settings app in the light and the dark theme, in one place: colours, the
//! font, corner radii, spacing and the form elements (text fields, combo boxes, buttons,
//! switches).
//!
//! The look follows Scry's settings window (its design tokens `ui/src/styles/base.css` and
//! `ui/src/settings/settings.css`): the same colours, accent (`#7c5cff`), font (Segoe UI Variable
//! Text) and corner radii (8 px for widgets and cards, 12 px for windows), but more compact: rows
//! of about 32 px instead of 52 px and gaps of 4–6 px instead of 8 px. `docs/settings.md` lists
//! every token with the value used here.
//!
//! Every text colour has a contrast of at least 4.5:1 (WCAG 2, level AA) against the backgrounds
//! it is drawn on (the page, a text field, a combo box or button, a selected entry), and the text
//! of a disabled widget at least 3:1 (the test `text_has_enough_contrast_in_both_themes`). Where
//! a Scry colour misses that, a darker or lighter shade of it is used (see [`DARK`], [`LIGHT`]).
//!
//! Combo boxes, text fields ([`super::widgets::field`]), drag values, sliders, buttons and
//! switches have the same height ([`INPUT_HEIGHT`]).
//!
//! The colours depend on the theme, so they are read through [`palette`], which follows the
//! theme of the frame being drawn ([`follow`], called at the start of every frame; egui draws on
//! one thread).

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Shadow, Stroke, Style,
    TextStyle, Theme, Vec2, epaint,
};

/// The colours of one theme (Scry's tokens; translucent ones mixed over the page).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Palette {
    /// The page, the sidebar and the toolbar (`--bg-solid`).
    pub bg: Color32,
    /// Cards: list entries, groups of fields (`--surface`).
    pub surface: Color32,
    /// A navigation entry under the pointer (`--surface-hover`).
    pub surface_hover: Color32,
    /// Lines: separators, the edges of cards and panels (`--border`).
    pub border: Color32,
    /// The background of the open page in the navigation and of selected entries
    /// (`--selected`: the accent at 22 % in the dark and 16 % in the light theme).
    pub selected: Color32,
    /// The accent as a fill: a switched-on switch (`--accent`).
    pub accent: Color32,
    /// The accent as text and lines: links, the focus outline, the text of a selected entry. The
    /// accent itself has too little contrast for text (3.5:1 on a dark text field, 4.3:1 on a
    /// light one), so this is a lighter (dark theme) or darker (light theme) shade of it.
    pub accent_fg: Color32,
    /// The fill of the primary button (**Save**). Scry's accent with white text has 4.35:1, so a
    /// slightly darker shade.
    pub primary: Color32,
    /// The fill of the primary button under the pointer.
    pub primary_hover: Color32,
    /// Text on [`Self::accent`] and [`Self::primary`] (`--accent-text`).
    pub on_accent: Color32,
    /// Normal text (labels, values; `--text`).
    pub text: Color32,
    /// The text of buttons and combo boxes.
    pub widget_text: Color32,
    /// Weak text: hints, ⓘ, "not set", placeholders of text fields, the other entries of the
    /// navigation (`--text-dim`). Scry's fainter `--text-faint` (placeholders) has only 3.1:1
    /// (dark) and 2.8:1 (light) on a text field and is not used.
    pub weak: Color32,
    /// Errors (`--error`).
    pub error: Color32,
    /// Warnings (and "not in the list", "Set, but not used"; `--warning`).
    pub warning: Color32,
    /// Success (`--ok`).
    pub ok: Color32,
    /// Links.
    pub link: Color32,
    /// The shadow of dialogs (`--shadow`).
    pub shadow: Color32,
}

/// The dark theme.
pub(crate) const DARK: Palette = Palette {
    bg: Color32::from_rgb(0x1c, 0x1c, 0x20),
    surface: Color32::from_rgb(0x27, 0x27, 0x2b),
    surface_hover: Color32::from_rgb(0x2e, 0x2e, 0x32),
    border: Color32::from_rgb(0x30, 0x30, 0x34),
    selected: Color32::from_rgb(0x31, 0x2a, 0x51),
    accent: ACCENT,
    accent_fg: Color32::from_rgb(0xa9, 0x96, 0xff),
    primary: Color32::from_rgb(0x6a, 0x4b, 0xf0),
    primary_hover: Color32::from_rgb(0x73, 0x54, 0xf7),
    on_accent: Color32::WHITE,
    text: Color32::from_rgb(0xf2, 0xf2, 0xf5),
    widget_text: Color32::from_rgb(0xf2, 0xf2, 0xf5),
    weak: Color32::from_rgb(0xa1, 0xa1, 0xa4),
    error: Color32::from_rgb(0xf8, 0x71, 0x71),
    warning: Color32::from_rgb(0xfb, 0xbf, 0x24),
    ok: Color32::from_rgb(0x4a, 0xde, 0x80),
    link: Color32::from_rgb(0xa9, 0x96, 0xff),
    shadow: Color32::from_black_alpha(115),
};

/// The light theme. Scry's success colour `#16a34a` has 3.2:1 on the page; `#15803d` is the
/// next darker shade of the same green. Cards are white instead of Scry's 4 % black
/// (`#f0f0f2`), on which errors (4.2:1) and weak text (4.5:1, rounded) were too faint.
pub(crate) const LIGHT: Palette = Palette {
    bg: Color32::from_rgb(0xfa, 0xfa, 0xfc),
    surface: Color32::WHITE,
    surface_hover: Color32::from_rgb(0xeb, 0xeb, 0xed),
    border: Color32::from_rgb(0xe4, 0xe4, 0xe5),
    selected: Color32::from_rgb(0xe6, 0xe1, 0xfc),
    accent: ACCENT,
    accent_fg: Color32::from_rgb(0x5b, 0x3a, 0xe0),
    primary: Color32::from_rgb(0x6a, 0x4b, 0xf0),
    primary_hover: Color32::from_rgb(0x73, 0x54, 0xf7),
    on_accent: Color32::WHITE,
    text: Color32::from_rgb(0x18, 0x18, 0x1b),
    widget_text: Color32::from_rgb(0x18, 0x18, 0x1b),
    weak: Color32::from_rgb(0x6e, 0x6e, 0x70),
    error: Color32::from_rgb(0xdc, 0x26, 0x26),
    warning: Color32::from_rgb(0xb4, 0x53, 0x09),
    ok: Color32::from_rgb(0x15, 0x80, 0x3d),
    link: Color32::from_rgb(0x5b, 0x3a, 0xe0),
    shadow: Color32::from_black_alpha(46),
};

/// Scry's accent (`--accent`).
pub(crate) const ACCENT: Color32 = Color32::from_rgb(0x7c, 0x5c, 0xff);

// ---------------------------------------------------------------------------------------------
// Form elements. Scry is still revising its `--field*` and `--chevron` tokens; everything about
// text fields, combo boxes, buttons and switches is here, so that the final values only change
// this block.
// ---------------------------------------------------------------------------------------------

/// The colours of the form elements of one theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Form {
    /// Text fields, combo boxes, buttons and the lists of combo boxes: opaque, so that a list
    /// never shows through (`--field`, `--field-solid`).
    pub fill: Color32,
    /// The fill of a button or combo box under the pointer (Scry: `--surface-hover`).
    pub fill_hover: Color32,
    /// The fill while it is pressed.
    pub fill_active: Color32,
    /// The edge (`--field-border`).
    pub border: Color32,
    /// The edge under the pointer (`--field-border-hover`).
    pub border_hover: Color32,
    /// The arrow of a combo box (the stroke of `--chevron`).
    pub chevron: Color32,
    /// The track of a switched-off switch.
    pub toggle_off: Color32,
}

/// The form elements in the dark theme.
pub(crate) const DARK_FORM: Form = Form {
    fill: Color32::from_rgb(0x26, 0x26, 0x2b),
    fill_hover: Color32::from_rgb(0x37, 0x37, 0x3c),
    fill_active: Color32::from_rgb(0x3e, 0x3e, 0x43),
    border: Color32::from_rgb(0x44, 0x44, 0x49),
    border_hover: Color32::from_rgb(0x5e, 0x5e, 0x62),
    chevron: Color32::from_rgb(0xc8, 0xc8, 0xd0),
    toggle_off: Color32::from_rgb(0x44, 0x44, 0x49),
};

/// The form elements in the light theme.
pub(crate) const LIGHT_FORM: Form = Form {
    fill: Color32::WHITE,
    fill_hover: Color32::from_rgb(0xf0, 0xf0, 0xf0),
    fill_active: Color32::from_rgb(0xe6, 0xe6, 0xe8),
    border: Color32::from_rgb(0xd6, 0xd6, 0xd6),
    border_hover: Color32::from_rgb(0xb2, 0xb2, 0xb2),
    chevron: Color32::from_rgb(0x52, 0x52, 0x5b),
    toggle_off: Color32::from_rgb(0xd6, 0xd6, 0xd6),
};

/// The height of every input widget: combo boxes, text fields, drag values, sliders, buttons,
/// switches (Scry: 32 px).
pub(crate) const INPUT_HEIGHT: f32 = 26.0;

/// The space between the text of a button or combo box and its edge (Scry: 6 × 12 px).
pub(crate) const BUTTON_PADDING: Vec2 = Vec2::new(8.0, 3.0);

/// The size of the track of a switch (Scry: an 18 px check box drawn as a switch).
pub(crate) const TOGGLE_SIZE: Vec2 = Vec2::new(30.0, 16.0);

/// The width of the arrow of a combo box (Scry: 12 px).
pub(crate) const CHEVRON_WIDTH: f32 = 9.0;

/// The corner radius of widgets, cards and navigation entries (`--radius-sm`).
pub(crate) const RADIUS: u8 = 8;

// ---------------------------------------------------------------------------------------------
// Layout.
// ---------------------------------------------------------------------------------------------

/// The corner radius of dialogs (`--radius`).
pub(crate) const RADIUS_LARGE: u8 = 12;

/// The space between widgets (Scry: `--gap`, 8 px).
pub(crate) const ITEM_SPACING: Vec2 = Vec2::new(6.0, 4.0);

/// The vertical space between the rows of a grid of fields: with [`INPUT_HEIGHT`] a row is
/// 32 px (Scry: 8 px above and below each row, 52 px).
pub(crate) const ROW_GAP: f32 = 6.0;

/// The space between the label column and the editor column of a grid (Scry: 16 px).
pub(crate) const COLUMN_GAP: f32 = 12.0;

/// The indentation of nested content (Scry: the 14 px padding of a nested group).
pub(crate) const INDENT: f32 = 14.0;

/// The space inside a card (Scry: 10–16 px).
pub(crate) const CARD_MARGIN: Margin = Margin::symmetric(8, 5);

/// The height of a navigation entry (Scry: 8 px above and below the text, about 35 px).
pub(crate) const NAV_HEIGHT: f32 = 26.0;

/// The space left of the text of a navigation entry (Scry: 12 px).
pub(crate) const NAV_PADDING: f32 = 10.0;

/// Text sizes: body text and buttons (Scry: 14 px), small text (Scry: 0.82 em), monospace, the
/// page title (Scry: 1.3 em) and section titles (Scry: 1.05 em).
pub(crate) const BODY_SIZE: f32 = 14.0;
pub(crate) const SMALL_SIZE: f32 = 11.5;
pub(crate) const MONOSPACE_SIZE: f32 = 13.0;
pub(crate) const HEADING_SIZE: f32 = 18.0;
pub(crate) const SECTION_SIZE: f32 = 15.0;

/// The opacity of a disabled widget (Scry: 0.5).
const DISABLED_ALPHA: f32 = 0.5;

/// The colours of the TOML highlighter of the text editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Syntax {
    pub comment: Color32,
    pub header: Color32,
    pub key: Color32,
    pub string: Color32,
    pub other: Color32,
}

/// The highlighter in the dark theme (comments lighter than before: on the lighter text field
/// `#7f849c` had 4.1:1).
const DARK_SYNTAX: Syntax = Syntax {
    comment: Color32::from_rgb(0x93, 0x99, 0xb2),
    header: Color32::from_rgb(0x89, 0xb4, 0xfa),
    key: Color32::from_rgb(0xf5, 0xc2, 0xe7),
    string: Color32::from_rgb(0xa6, 0xe3, 0xa1),
    other: Color32::from_rgb(0xcd, 0xd6, 0xf4),
};

/// The highlighter in the light theme (strings a darker green than before: 3.3:1 was too little).
const LIGHT_SYNTAX: Syntax = Syntax {
    comment: Color32::from_rgb(0x6c, 0x6f, 0x85),
    header: Color32::from_rgb(0x1e, 0x66, 0xf5),
    key: Color32::from_rgb(0x88, 0x39, 0xef),
    string: Color32::from_rgb(0x2d, 0x7a, 0x1f),
    other: Color32::from_rgb(0x4c, 0x4f, 0x69),
};

/// The colours of the highlighter in the dark (`true`) or the light theme.
pub(crate) const fn syntax(dark: bool) -> Syntax {
    if dark { DARK_SYNTAX } else { LIGHT_SYNTAX }
}

thread_local! {
    /// The theme of the frame being drawn (egui's default theme is dark).
    static DARK_MODE: Cell<bool> = const { Cell::new(true) };
}

/// The colours of the theme of the frame being drawn.
pub(crate) fn palette() -> &'static Palette {
    if DARK_MODE.with(Cell::get) { &DARK } else { &LIGHT }
}

/// The palette of `theme`.
pub(crate) const fn of(theme: Theme) -> &'static Palette {
    match theme {
        Theme::Dark => &DARK,
        Theme::Light => &LIGHT,
    }
}

/// The form colours of `theme`.
pub(crate) const fn form_of(theme: Theme) -> &'static Form {
    match theme {
        Theme::Dark => &DARK_FORM,
        Theme::Light => &LIGHT_FORM,
    }
}

/// The theme `visuals` belong to.
pub(crate) const fn theme_of(visuals: &egui::Visuals) -> Theme {
    if visuals.dark_mode { Theme::Dark } else { Theme::Light }
}

/// The look of an input widget in one state.
fn widget(fill: Color32, border: Color32, text: Color32, width: f32) -> egui::style::WidgetVisuals {
    egui::style::WidgetVisuals {
        bg_fill: fill,
        weak_bg_fill: fill,
        bg_stroke: Stroke::new(1.0_f32, border),
        corner_radius: CornerRadius::same(RADIUS),
        fg_stroke: Stroke::new(width, text),
        expansion: 0.0,
    }
}

/// `style` with the colours of `theme`, the font sizes and the compact spacing.
pub(crate) fn styled(mut style: Style, theme: Theme) -> Style {
    let p = of(theme);
    let f = form_of(theme);
    let v = &mut style.visuals;
    v.override_text_color = None;
    v.weak_text_color = Some(p.weak);
    v.error_fg_color = p.error;
    v.warn_fg_color = p.warning;
    v.hyperlink_color = p.link;
    v.disabled_alpha = DISABLED_ALPHA;
    v.panel_fill = p.bg;
    v.window_fill = f.fill;
    v.window_stroke = Stroke::new(1.0_f32, p.border);
    v.extreme_bg_color = f.fill;
    v.text_edit_bg_color = None;
    v.faint_bg_color = p.surface;
    v.code_bg_color = p.surface_hover;
    v.window_corner_radius = CornerRadius::same(RADIUS_LARGE);
    v.menu_corner_radius = CornerRadius::same(RADIUS);
    // Scry: `0 18px 48px`; menus and lists of combo boxes a smaller one.
    v.window_shadow = Shadow { offset: [0, 18], blur: 48, spread: 0, color: p.shadow };
    v.popup_shadow = Shadow { offset: [0, 6], blur: 16, spread: 0, color: p.shadow };
    v.interact_cursor = Some(egui::CursorIcon::PointingHand);
    // The accent marks selected entries and the focus (Scry: a 2 px accent outline).
    v.selection.bg_fill = p.selected;
    v.selection.stroke = Stroke::new(1.5_f32, p.accent_fg);
    v.text_cursor.stroke = Stroke::new(2.0_f32, p.accent_fg);
    let w = &mut v.widgets;
    // Lines, frames of groups, separators and labels.
    w.noninteractive = egui::style::WidgetVisuals {
        bg_fill: p.bg,
        weak_bg_fill: p.surface,
        bg_stroke: Stroke::new(1.0_f32, p.border),
        corner_radius: CornerRadius::same(RADIUS),
        fg_stroke: Stroke::new(1.0_f32, p.text),
        expansion: 0.0,
    };
    w.inactive = widget(f.fill, f.border, p.widget_text, 1.0);
    w.hovered = widget(f.fill_hover, f.border_hover, p.widget_text, 1.5);
    w.active = widget(f.fill_active, p.accent_fg, p.widget_text, 2.0);
    // An open combo box or menu has the focus outline.
    w.open = widget(f.fill, p.accent_fg, p.widget_text, 1.0);
    // Check boxes and the rail of sliders use `bg_fill`: the edge colour keeps them visible.
    w.inactive.bg_fill = f.toggle_off;
    w.hovered.bg_fill = f.border_hover;
    let s = &mut style.spacing;
    s.item_spacing = ITEM_SPACING;
    s.button_padding = BUTTON_PADDING;
    s.interact_size.y = INPUT_HEIGHT;
    s.indent = INDENT;
    s.icon_width = BODY_SIZE;
    s.icon_width_inner = BODY_SIZE / 2.0;
    s.icon_spacing = 6.0;
    s.menu_margin = Margin::same(4);
    s.window_margin = Margin::same(10);
    let sizes = [
        (TextStyle::Small, SMALL_SIZE, FontFamily::Proportional),
        (TextStyle::Body, BODY_SIZE, FontFamily::Proportional),
        (TextStyle::Button, BODY_SIZE, FontFamily::Proportional),
        (TextStyle::Monospace, MONOSPACE_SIZE, FontFamily::Monospace),
        (TextStyle::Heading, HEADING_SIZE, FontFamily::Proportional),
    ];
    for (text_style, size, family) in sizes {
        style.text_styles.insert(text_style, FontId::new(size, family));
    }
    style
}

/// Sets the styles of both themes (the window follows the Windows setting).
pub(crate) fn install(ctx: &egui::Context) {
    for theme in [Theme::Dark, Theme::Light] {
        ctx.style_mut_of(theme, |style| *style = styled(style.clone(), theme));
    }
    follow(ctx);
}

/// Records the theme of the frame that is drawn now (for [`palette`]).
pub(crate) fn follow(ctx: &egui::Context) {
    let dark = ctx.style().visuals.dark_mode;
    DARK_MODE.with(|d| d.set(dark));
}

/// Paints the arrow of a combo box (Scry's `--chevron`: a "v" of two lines), in place of egui's
/// filled triangle. The signature is the one of [`egui::ComboBox::icon`].
pub(crate) fn paint_chevron(ui: &egui::Ui, rect: egui::Rect, _visuals: &egui::style::WidgetVisuals, _open: bool) {
    let color = form_of(theme_of(ui.visuals())).chevron;
    let c = rect.center();
    let half = CHEVRON_WIDTH / 2.0;
    let points = vec![
        egui::pos2(c.x - half, c.y - half / 2.0),
        egui::pos2(c.x, c.y + half / 2.0),
        egui::pos2(c.x + half, c.y - half / 2.0),
    ];
    ui.painter().add(epaint::PathShape::line(points, Stroke::new(1.5_f32, color)));
}

// ---------------------------------------------------------------------------------------------
// Font.
// ---------------------------------------------------------------------------------------------

/// The font files of the interface, tried in this order in the Windows font folder: Segoe UI
/// Variable (its default instance is the "Text" optical size at regular weight, Scry's
/// `Segoe UI Variable Text`), then Segoe UI. They are read at run time and never shipped with
/// Tessera (licence).
pub(crate) const UI_FONT_FILES: [&str; 2] = ["SegUIVar.ttf", "segoeui.ttf"];

/// The font folder of Windows (`%WINDIR%\Fonts`).
pub(crate) fn windows_font_dir() -> PathBuf {
    std::env::var_os("WINDIR").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from).join("Fonts")
}

/// The first of [`UI_FONT_FILES`] in `dir` that is a TrueType font, with its name and content;
/// `None` when there is none (the built-in font is used then).
pub(crate) fn read_ui_font(dir: &Path) -> Option<(&'static str, Vec<u8>)> {
    UI_FONT_FILES.iter().find_map(|name| {
        let bytes = std::fs::read(dir.join(name)).ok()?;
        is_font(&bytes).then_some((*name, bytes))
    })
}

/// Whether `bytes` look like a TrueType or OpenType font with the tables text needs: egui stops
/// the program when a font cannot be read, so a damaged file is skipped instead.
fn is_font(bytes: &[u8]) -> bool {
    let u16_at = |at: usize| bytes.get(at..at + 2).map(|b| usize::from(u16::from_be_bytes([b[0], b[1]])));
    let u32_at = |at: usize| {
        bytes.get(at..at + 4).and_then(|b| usize::try_from(u32::from_be_bytes([b[0], b[1], b[2], b[3]])).ok())
    };
    if !matches!(bytes.get(..4), Some([0, 1, 0, 0] | b"true" | b"OTTO")) {
        return false;
    }
    let Some(tables) = u16_at(4) else { return false };
    let mut found = 0;
    for i in 0..tables {
        let record = 12 + 16 * i;
        let (Some(tag), Some(offset), Some(len)) =
            (bytes.get(record..record + 4), u32_at(record + 8), u32_at(record + 12))
        else {
            return false;
        };
        if offset.checked_add(len).is_none_or(|end| end > bytes.len()) {
            return false;
        }
        if matches!(tag, b"cmap" | b"head" | b"hhea") {
            found += 1;
        }
    }
    found == 3
}

/// egui's fonts with `ui_font` (name and content) as the first font of proportional text; the
/// built-in fonts stay behind it for the symbols it lacks (⛔, ⏺, emoji).
pub(crate) fn font_definitions(ui_font: Option<(&str, Vec<u8>)>) -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    if let Some((name, bytes)) = ui_font {
        fonts.font_data.insert(name.to_owned(), Arc::new(FontData::from_owned(bytes)));
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, name.to_owned());
    }
    fonts
}

/// Reads the font of the interface from `dir` (once, at the start) and gives it to egui; without
/// it the built-in font stays. Returns whether it was found.
pub(crate) fn install_fonts(ctx: &egui::Context, dir: &Path) -> bool {
    let font = read_ui_font(dir);
    match &font {
        Some((name, _)) => tracing::debug!(font = name, "the settings use the Windows font"),
        None => tracing::info!(dir = %dir.display(), "no Segoe UI font found; the settings use the built-in font"),
    }
    let found = font.is_some();
    ctx.set_fonts(font_definitions(font));
    found
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use eframe::egui::Slider;

    use super::super::widgets;
    use super::*;

    /// The relative luminance of an opaque colour (WCAG 2).
    fn luminance(c: Color32) -> f64 {
        let lin = |v: u8| {
            let v = f64::from(v) / 255.0;
            if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
    }

    /// `c` (premultiplied, possibly translucent) drawn over the opaque `bg`.
    fn over(c: Color32, bg: Color32) -> Color32 {
        let a = f32::from(c.a()) / 255.0;
        let mix = |c: u8, b: u8| (f32::from(c) + f32::from(b) * (1.0 - a)).round().min(255.0) as u8;
        Color32::from_rgb(mix(c.r(), bg.r()), mix(c.g(), bg.g()), mix(c.b(), bg.b()))
    }

    fn contrast(fg: Color32, bg: Color32) -> f64 {
        let (a, b) = (luminance(over(fg, bg)), luminance(bg));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    fn style_of(theme: Theme) -> Style {
        let visuals = if theme == Theme::Dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        styled(Style { visuals, ..Style::default() }, theme)
    }

    /// Every text colour against every background it is drawn on, in both themes: at least
    /// 4.5:1, and 3:1 for the text of disabled widgets.
    #[test]
    fn text_has_enough_contrast_in_both_themes() {
        for theme in [Theme::Dark, Theme::Light] {
            let style = style_of(theme);
            let v = &style.visuals;
            let p = of(theme);
            let page = v.panel_fill;
            let field = v.text_edit_bg_color();
            let popup = v.window_fill;
            let plain = [
                ("text", v.text_color()),
                ("weak text (hints, ⓘ, not set, placeholders, navigation)", v.weak_text_color()),
                ("errors", v.error_fg_color),
                ("warnings, not in the list", v.warn_fg_color),
                ("success", p.ok),
                ("links", v.hyperlink_color),
            ];
            for (what, fg) in plain {
                let backgrounds =
                    [("page", page), ("text field", field), ("list of a combo box", popup), ("card", p.surface)];
                for (on, bg) in backgrounds {
                    let c = contrast(fg, bg);
                    assert!(c >= 4.5, "{theme:?}: {what} on the {on}: {c:.2}:1");
                }
            }
            for (state, w) in [("inactive", &v.widgets.inactive), ("hovered", &v.widgets.hovered)] {
                let c = contrast(w.fg_stroke.color, w.weak_bg_fill);
                assert!(c >= 4.5, "{theme:?}: the text of a {state} combo box or button: {c:.2}:1");
                let disabled = w.fg_stroke.color.gamma_multiply(v.disabled_alpha());
                let bg = over(w.weak_bg_fill.gamma_multiply(v.disabled_alpha()), page);
                let c = contrast(disabled, bg);
                assert!(c >= 3.0, "{theme:?}: the text of a disabled {state} widget: {c:.2}:1");
            }
            let c = contrast(v.selection.stroke.color, v.selection.bg_fill);
            assert!(c >= 4.5, "{theme:?}: a selected entry: {c:.2}:1");
            // The open page in the navigation: normal text on the selected background.
            let c = contrast(p.text, p.selected);
            assert!(c >= 4.5, "{theme:?}: the open page in the navigation: {c:.2}:1");
            for (what, fill) in [("primary button", p.primary), ("primary button under the pointer", p.primary_hover)] {
                let c = contrast(p.on_accent, fill);
                assert!(c >= 4.5, "{theme:?}: the text of the {what}: {c:.2}:1");
            }
            // A switched-on switch and the focus outline stand out from the page (3:1, WCAG 1.4.11).
            for (what, fg) in [("switch", p.accent), ("focus outline", v.selection.stroke.color)] {
                let c = contrast(fg, page);
                assert!(c >= 3.0, "{theme:?}: the {what} on the page: {c:.2}:1");
            }
            let x = syntax(theme == Theme::Dark);
            for (what, fg) in [
                ("comments", x.comment),
                ("headers", x.header),
                ("keys", x.key),
                ("strings", x.string),
                ("values", x.other),
            ] {
                let c = contrast(fg, v.text_edit_bg_color());
                assert!(c >= 4.5, "{theme:?}: TOML {what} in the text editor: {c:.2}:1");
            }
            // The palette is what the style uses.
            assert_eq!((v.error_fg_color, v.warn_fg_color, v.weak_text_color()), (p.error, p.warning, p.weak));
        }
    }

    /// Combo boxes, text fields, drag values, sliders, buttons and switches are as high as each
    /// other.
    #[test]
    fn input_widgets_have_the_same_height() {
        for theme in [Theme::Dark, Theme::Light] {
            let ctx = egui::Context::default();
            install(&ctx);
            ctx.set_theme(theme);
            let mut heights = Vec::new();
            for _ in 0..2 {
                heights.clear();
                let _ = ctx.run(egui::RawInput::default(), |c| {
                    egui::CentralPanel::default().show(c, |ui| {
                        let mut text = "text".to_owned();
                        let mut code = "code".to_owned();
                        let mut n = 1.0_f32;
                        let mut sel = 0;
                        let mut on = true;
                        heights.push(("text field", ui.add(widgets::field(&mut text)).rect.height()));
                        let mono = widgets::field(&mut code).font(egui::TextStyle::Monospace);
                        heights.push(("monospace text field", ui.add(mono).rect.height()));
                        heights.push(("drag value", ui.add(egui::DragValue::new(&mut n)).rect.height()));
                        heights.push(("slider", ui.add(Slider::new(&mut n, 0.0..=2.0)).rect.height()));
                        heights.push(("button", ui.button("Remove").rect.height()));
                        heights.push(("switch", widgets::toggle(ui, &mut on).rect.height()));
                        let combo = widgets::combo("c").selected_text("not set").show_ui(ui, |ui| {
                            ui.selectable_value(&mut sel, 0, "a");
                        });
                        heights.push(("combo box", combo.response.rect.height()));
                    });
                });
            }
            let first = heights[0].1;
            for (what, h) in &heights {
                assert!(
                    (h - first).abs() <= 0.5,
                    "{theme:?}: {what} is {h} px, the text field {first} px: {heights:?}"
                );
            }
            assert!((first - INPUT_HEIGHT).abs() <= 0.5, "{heights:?}");
            follow(&ctx);
            assert_eq!(*palette(), *of(theme), "the palette follows the theme of the frame");
        }
    }

    /// The spacing is compact: gaps of 4–6 px, rows of a grid of fields 30–36 px apart (Scry:
    /// 8 px and 52 px), the corner radii and font sizes of Scry.
    #[test]
    fn spacing_is_compact() {
        for theme in [Theme::Dark, Theme::Light] {
            let style = style_of(theme);
            let s = &style.spacing;
            assert_eq!(s.item_spacing, Vec2::new(6.0, 4.0));
            assert!((4.0..=6.0).contains(&ROW_GAP), "{ROW_GAP}");
            assert_eq!(s.interact_size.y, INPUT_HEIGHT);
            assert_eq!(s.button_padding, BUTTON_PADDING);
            assert_eq!(s.indent, INDENT);
            let v = &style.visuals;
            assert_eq!(v.widgets.inactive.corner_radius, CornerRadius::same(8));
            assert_eq!(v.window_corner_radius, CornerRadius::same(12));
            assert_eq!(v.widgets.hovered.expansion, 0.0, "widgets do not grow under the pointer");
            assert_eq!(style.text_styles[&TextStyle::Body].size, 14.0);
        }
        // Two rows of a grid of fields, measured.
        let ctx = egui::Context::default();
        install(&ctx);
        let mut tops = Vec::new();
        for _ in 0..2 {
            tops.clear();
            let _ = ctx.run(egui::RawInput::default(), |c| {
                egui::CentralPanel::default().show(c, |ui| {
                    widgets::grid(ui, "rows", |ui| {
                        for i in 0..2 {
                            ui.label(format!("Field {i}"));
                            let mut text = String::new();
                            tops.push(ui.add(widgets::field(&mut text)).rect.top());
                            ui.end_row();
                        }
                    });
                });
            });
        }
        let pitch = tops[1] - tops[0];
        assert!((30.0..=36.0).contains(&pitch), "a row of fields is {pitch} px high");
    }

    /// Where Windows has Segoe UI, egui reads it, and text fields, combo boxes and buttons keep
    /// their height with it (it is taller than the built-in font). Nothing to check elsewhere.
    #[test]
    fn windows_font_is_used_when_present() {
        let dir = windows_font_dir();
        if read_ui_font(&dir).is_none() {
            return;
        }
        let ctx = egui::Context::default();
        assert!(install_fonts(&ctx, &dir));
        install(&ctx);
        let mut heights = Vec::new();
        for _ in 0..2 {
            heights.clear();
            let _ = ctx.run(egui::RawInput::default(), |c| {
                egui::CentralPanel::default().show(c, |ui| {
                    let mut text = "Tessera".to_owned();
                    heights.push(ui.add(widgets::field(&mut text)).rect.height());
                    heights.push(ui.button("Save").rect.height());
                    heights
                        .push(widgets::combo("c").selected_text("not set").show_ui(ui, |_| {}).response.rect.height());
                });
            });
        }
        assert!(heights.iter().all(|h| (h - INPUT_HEIGHT).abs() <= 0.5), "{heights:?}");
        let row = ctx.fonts_mut(|f| f.row_height(&FontId::proportional(BODY_SIZE)));
        assert!(row > 17.0, "Segoe UI is taller than the built-in font: {row}");
    }

    /// Without the Windows font the built-in fonts stay; a damaged file is skipped; a font is
    /// put in front of the built-in ones.
    #[test]
    fn font_falls_back_without_file() {
        let dir = std::env::temp_dir().join(format!("tessera-settings-fonts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let default = FontDefinitions::default();

        // No file.
        assert!(read_ui_font(&dir).is_none());
        let fonts = font_definitions(read_ui_font(&dir));
        assert_eq!(fonts.families, default.families);
        assert_eq!(fonts.font_data.keys().collect::<Vec<_>>(), default.font_data.keys().collect::<Vec<_>>());
        let ctx = egui::Context::default();
        assert!(!install_fonts(&ctx, &dir));
        let _ = ctx.run(egui::RawInput::default(), |c| {
            egui::CentralPanel::default().show(c, |ui| ui.label("text"));
        });

        // A file that is no font.
        std::fs::write(dir.join(UI_FONT_FILES[0]), b"not a font").unwrap();
        assert!(read_ui_font(&dir).is_none());

        // A font file (only the table directory): the second name is used when the first is
        // damaged, and it comes first in proportional text.
        let mut font = vec![0, 1, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0];
        for tag in [b"cmap", b"head", b"hhea"] {
            font.extend_from_slice(tag);
            font.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 4]);
        }
        std::fs::write(dir.join(UI_FONT_FILES[1]), &font).unwrap();
        let found = read_ui_font(&dir);
        assert_eq!(found.as_ref().map(|(name, _)| *name), Some(UI_FONT_FILES[1]));
        let fonts = font_definitions(found);
        assert_eq!(fonts.families[&FontFamily::Proportional][0], UI_FONT_FILES[1]);
        assert_eq!(fonts.families[&FontFamily::Proportional][1..], default.families[&FontFamily::Proportional][..]);
        assert_eq!(fonts.families[&FontFamily::Monospace], default.families[&FontFamily::Monospace]);

        // A table that points past the end of the file.
        font[12 + 12 + 3] = 200;
        std::fs::write(dir.join(UI_FONT_FILES[1]), &font).unwrap();
        assert!(read_ui_font(&dir).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
