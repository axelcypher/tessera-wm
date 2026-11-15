//! The look of the settings app in the dark and the light theme, in one place: colours, the
//! font, corner radii, spacing and the form elements (text fields, combo boxes, buttons,
//! check boxes, switches).
//!
//! The colours are the monochrome scheme the client chose (14.11.2026): a near-black page,
//! cards and tiles one step lighter with a faint edge, white as the only accent (the outline of
//! a selected tile, a switch that is on, the underline of the open tab, the fill of **Save**),
//! and muted status colours. The light theme mirrors it (white cards on a light grey page, black
//! as the accent). `docs/settings.md` lists every colour.
//!
//! Text has four levels that look different at a glance: normal text ([`Palette::text`]),
//! secondary text for help and descriptions ([`Palette::weak`]), values that are not set and
//! placeholders in grey italics ([`Palette::unset`]), and links ([`Palette::link`], underlined,
//! with an arrow).
//!
//! Every text colour has a contrast of at least 4.5:1 (WCAG 2, level AA) against the backgrounds
//! it is drawn on (the page, a card, a text field, a combo box or button, a tile under the
//! pointer), and the text of a disabled widget at least 3:1 (the test
//! `text_has_enough_contrast_in_both_themes`).
//!
//! Combo boxes, text fields ([`super::widgets::field`]), drag values, sliders, buttons and
//! check boxes have the same height ([`INPUT_HEIGHT`]).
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

/// The colours of one theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Palette {
    /// The page, the title bar and the tab rows.
    pub bg: Color32,
    /// Cards and tiles: groups of fields, list entries, the tiles of a page.
    pub surface: Color32,
    /// A tile, tab or list entry under the pointer.
    pub surface_hover: Color32,
    /// Lines: the edges of cards and tiles, separators.
    pub border: Color32,
    /// Stronger lines: the edge of a tile under the pointer, the line below the tab rows.
    pub border_strong: Color32,
    /// The background of selected entries (a selected app, a selected widget, a chosen tile).
    pub selected: Color32,
    /// The accent as a fill: a ticked check box, a switch that is on.
    pub accent: Color32,
    /// The accent as lines: the outline of a selected tile, the focus outline, the underline of
    /// the open tab.
    pub accent_fg: Color32,
    /// The fill of the primary button (**Save**).
    pub primary: Color32,
    /// The fill of the primary button under the pointer.
    pub primary_hover: Color32,
    /// Text and marks on [`Self::accent`] and [`Self::primary`].
    pub on_accent: Color32,
    /// Normal text (titles, labels, values).
    pub text: Color32,
    /// The text of buttons and combo boxes.
    pub widget_text: Color32,
    /// Secondary text: help lines, descriptions, the summaries on tiles, tabs that are not open.
    pub weak: Color32,
    /// Values that are not set and the placeholders of text fields, drawn in italics so that
    /// they differ from the secondary text. The client chose `#8a8a8a`; that has 4.497:1 on a
    /// tile under the pointer, so the dark theme uses `#8b8b8b` (4.56:1).
    pub unset: Color32,
    /// Errors.
    pub error: Color32,
    /// Warnings (and "not in the list", "Set, but not used").
    pub warning: Color32,
    /// Success.
    pub ok: Color32,
    /// Information.
    pub info: Color32,
    /// Links (underlined, with an arrow).
    pub link: Color32,
    /// The shadow of dialogs and menus.
    pub shadow: Color32,
}

/// The dark theme: the monochrome scheme.
pub(crate) const DARK: Palette = Palette {
    bg: Color32::from_rgb(0x16, 0x16, 0x16),
    surface: Color32::from_rgb(0x1d, 0x1d, 0x1d),
    surface_hover: Color32::from_rgb(0x24, 0x24, 0x24),
    border: Color32::from_rgb(0x2a, 0x2a, 0x2a),
    border_strong: Color32::from_rgb(0x33, 0x33, 0x33),
    selected: Color32::from_rgb(0x24, 0x24, 0x24),
    accent: ACCENT,
    accent_fg: ACCENT,
    primary: ACCENT,
    primary_hover: Color32::from_rgb(0xf5, 0xf5, 0xf5),
    on_accent: Color32::from_rgb(0x16, 0x16, 0x16),
    text: Color32::from_rgb(0xed, 0xed, 0xed),
    widget_text: Color32::from_rgb(0xed, 0xed, 0xed),
    weak: Color32::from_rgb(0x9a, 0x9a, 0x9a),
    unset: Color32::from_rgb(0x8b, 0x8b, 0x8b),
    error: Color32::from_rgb(0xe0, 0x7a, 0x7a),
    warning: Color32::from_rgb(0xd6, 0xb2, 0x5e),
    ok: Color32::from_rgb(0x7f, 0xbf, 0x8f),
    info: Color32::from_rgb(0x8f, 0xa8, 0xc8),
    link: Color32::from_rgb(0xd4, 0xd4, 0xd4),
    shadow: Color32::from_black_alpha(140),
};

/// The light theme: the monochrome scheme mirrored (white cards on a light grey page, black as
/// the accent).
pub(crate) const LIGHT: Palette = Palette {
    bg: Color32::from_rgb(0xf5, 0xf5, 0xf5),
    surface: Color32::WHITE,
    surface_hover: Color32::from_rgb(0xee, 0xee, 0xee),
    border: Color32::from_rgb(0xe3, 0xe3, 0xe3),
    border_strong: Color32::from_rgb(0xcc, 0xcc, 0xcc),
    selected: Color32::from_rgb(0xee, 0xee, 0xee),
    accent: Color32::from_rgb(0x1f, 0x1f, 0x1f),
    accent_fg: Color32::from_rgb(0x1f, 0x1f, 0x1f),
    primary: Color32::from_rgb(0x1f, 0x1f, 0x1f),
    primary_hover: Color32::from_rgb(0x3a, 0x3a, 0x3a),
    on_accent: Color32::WHITE,
    text: Color32::from_rgb(0x16, 0x16, 0x16),
    widget_text: Color32::from_rgb(0x16, 0x16, 0x16),
    weak: Color32::from_rgb(0x5c, 0x5c, 0x5c),
    unset: Color32::from_rgb(0x6a, 0x6a, 0x6a),
    error: Color32::from_rgb(0xb3, 0x3a, 0x3a),
    warning: Color32::from_rgb(0x85, 0x60, 0x0e),
    ok: Color32::from_rgb(0x2e, 0x74, 0x42),
    info: Color32::from_rgb(0x3b, 0x5d, 0x8a),
    link: Color32::from_rgb(0x2b, 0x2b, 0x2b),
    shadow: Color32::from_black_alpha(40),
};

/// The accent of the dark theme: white, slightly dimmed.
pub(crate) const ACCENT: Color32 = Color32::from_rgb(0xe6, 0xe6, 0xe6);

// ---------------------------------------------------------------------------------------------
// Form elements: everything about text fields, combo boxes, buttons and check boxes is here.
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
}

/// The form elements in the dark theme.
pub(crate) const DARK_FORM: Form = Form {
    fill: Color32::from_rgb(0x1a, 0x1a, 0x1a),
    fill_hover: Color32::from_rgb(0x24, 0x24, 0x24),
    fill_active: Color32::from_rgb(0x2c, 0x2c, 0x2c),
    border: Color32::from_rgb(0x38, 0x38, 0x38),
    border_hover: Color32::from_rgb(0x55, 0x55, 0x55),
    chevron: Color32::from_rgb(0xb8, 0xb8, 0xb8),
};

/// The form elements in the light theme.
pub(crate) const LIGHT_FORM: Form = Form {
    fill: Color32::WHITE,
    fill_hover: Color32::from_rgb(0xf0, 0xf0, 0xf0),
    fill_active: Color32::from_rgb(0xe6, 0xe6, 0xe6),
    border: Color32::from_rgb(0xcf, 0xcf, 0xcf),
    border_hover: Color32::from_rgb(0xa6, 0xa6, 0xa6),
    chevron: Color32::from_rgb(0x52, 0x52, 0x52),
};

/// The height of every input widget: combo boxes, text fields, drag values, sliders, buttons,
/// check boxes (Scry: 32 px; compact 26–28 px).
pub(crate) const INPUT_HEIGHT: f32 = 26.0;

/// The space between the text of a button or combo box and its edge (Scry: 4 × 10 px; 3 px
/// above and below keep a button with Segoe UI at [`INPUT_HEIGHT`]).
pub(crate) const BUTTON_PADDING: Vec2 = Vec2::new(10.0, 3.0);

/// The space between the text of a text field and its edge (Scry: 0 × 10 px; egui's text field
/// needs 2 px above and below, the field is centred in [`INPUT_HEIGHT`]).
pub(crate) const FIELD_MARGIN: Margin = Margin::symmetric(10, 2);

/// The size of the box of a check box (Scry: a native 18 px check box in the accent colour).
pub(crate) const CHECKBOX_SIZE: f32 = 18.0;

/// The corner radius of the box of a check box (as Windows draws one).
pub(crate) const CHECKBOX_RADIUS: u8 = 4;

/// The width of the keyboard focus outline and its distance from the widget (Scry: a 2 px
/// accent outline with a 1 px offset on `:focus-visible`). Text fields, buttons and combo boxes
/// draw it on their edge (egui), check boxes, radio buttons, **Save** and navigation entries
/// around it.
pub(crate) const FOCUS_WIDTH: f32 = 2.0;
pub(crate) const FOCUS_GAP: f32 = 1.0;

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

/// The vertical space between the rows of a grid of fields, with the line between them in the
/// middle: 3 px above and below the line, so that with [`INPUT_HEIGHT`] a row is 32 px (Scry:
/// 8 px above and below, 52 px).
pub(crate) const ROW_GAP: f32 = 6.0;

/// The fixed heights of the rows of a grid of fields (without [`ROW_GAP`]), so that rows line up
/// on every page: a single-line row is as high as an input widget, a row with a help line below
/// the editor adds [`HELP_LINE_HEIGHT`]. Only exceptional editors (lists, nested conditions) are
/// taller. The label sits in the first line of its row. With [`ROW_GAP`] rows are 32 px apart,
/// with a help line 48 px.
pub(crate) const ROW_HEIGHT: f32 = INPUT_HEIGHT;
pub(crate) const HELP_LINE_HEIGHT: f32 = 16.0;
pub(crate) const ROW_HELP_HEIGHT: f32 = ROW_HEIGHT + HELP_LINE_HEIGHT;

/// The space between the label column and the editor column of a grid (Scry: 16 px).
pub(crate) const COLUMN_GAP: f32 = 12.0;

/// The width of the label column of a grid of fields (Scry: 240 px).
pub(crate) const LABEL_WIDTH: f32 = 200.0;

/// The space above a section title (Scry: 24 px between groups).
pub(crate) const GROUP_GAP: f32 = 12.0;

/// Smaller spaces between parts of a page (`ui.add_space`): below a title, between a row of
/// buttons and a list, before a block.
pub(crate) const GAP_XS: f32 = 2.0;
pub(crate) const GAP_S: f32 = 4.0;
pub(crate) const GAP_M: f32 = 6.0;
pub(crate) const GAP_L: f32 = 8.0;

/// The space below a page header and between blocks of a page.
pub(crate) const GAP_XL: f32 = 14.0;

// ---------------------------------------------------------------------------------------------
// The page layout (header, quick-choice tiles, tiles, cards) and the window chrome.
// ---------------------------------------------------------------------------------------------

/// The space around the text of a chip ("2 changed").
pub(crate) const CHIP_PADDING: Vec2 = Vec2::new(8.0, 2.0);
/// The space between tiles.
pub(crate) const TILE_GAP: f32 = 6.0;
/// The space inside a tile.
pub(crate) const TILE_PADDING: Vec2 = Vec2::new(12.0, 10.0);
/// The height of a tile that opens a subpage (title and summary in two lines).
pub(crate) const TILE_HEIGHT: f32 = 54.0;
/// The square of the icon of a tile, and the size of its glyph.
pub(crate) const TILE_ICON: f32 = 32.0;
pub(crate) const TILE_ICON_SIZE: f32 = 16.0;
/// A quick-choice tile: at least this wide and high; the tiles of a row share its width up to
/// [`CHOICE_MAX_WIDTH`] each and grow in height until every description fits.
pub(crate) const CHOICE_WIDTH: f32 = 172.0;
pub(crate) const CHOICE_MAX_WIDTH: f32 = 320.0;
pub(crate) const CHOICE_HEIGHT: f32 = 76.0;
/// The outline of a chosen quick-choice tile.
pub(crate) const SELECTED_WIDTH: f32 = 1.5;
/// A switch (on/off).
pub(crate) const SWITCH_SIZE: Vec2 = Vec2::new(36.0, 20.0);
/// The space inside the card of a section.
pub(crate) const SECTION_MARGIN: Margin = Margin::symmetric(12, 6);
/// The widest the content of a page gets (pages that need the room, like the rules or the
/// canvas, use the whole width).
pub(crate) const CONTENT_MAX_WIDTH: f32 = 880.0;
/// The title bar (app icon, areas, search, status, window buttons) and the row of page tabs.
pub(crate) const TITLE_BAR_HEIGHT: f32 = 40.0;
pub(crate) const TAB_ROW_HEIGHT: f32 = 36.0;
/// A window button of the title bar (minimize, maximize, close), as Windows 11 draws them.
pub(crate) const WINDOW_BUTTON_WIDTH: f32 = 46.0;
/// The width of the search field of the title bar.
pub(crate) const SEARCH_WIDTH: f32 = 240.0;
/// The underline of the open page tab.
pub(crate) const TAB_UNDERLINE: f32 = 2.0;

/// The number field and the unit choice (px / %) of a length.
pub(crate) const LENGTH_WIDTH: f32 = 64.0;
pub(crate) const LENGTH_UNIT_WIDTH: f32 = 44.0;

/// The narrowest a "⋯" menu or a list of suggestions gets.
pub(crate) const MENU_MIN_WIDTH: f32 = 160.0;

/// The space below the end of a page (scrolled to the bottom).
pub(crate) const PAGE_END: f32 = 2.0 * GROUP_GAP;

/// The widest a help line below a field gets (one line, longer ones end in "…"; Scry: the rest
/// of the row).
pub(crate) const HELP_MAX_WIDTH: f32 = 560.0;

/// The space between the window's left and right edges and what lines up along them: the page,
/// the page tabs, the icon of the title bar and the status line (Scry: 28 px).
pub(crate) const EDGE: f32 = 20.0;

/// The space between the page and the edge of the content area: [`EDGE`] at the sides (Scry:
/// 18 × 28 px).
pub(crate) const CONTENT_MARGIN: Margin = Margin::symmetric(EDGE as i8, 14);

/// The indentation of nested content (Scry: the 14 px padding of a nested group).
pub(crate) const INDENT: f32 = 14.0;

/// The space inside a card and a group (Scry: 10–16 px).
pub(crate) const CARD_MARGIN: Margin = Margin::symmetric(8, 5);

/// The space left and right of the text of a navigation entry (Scry: 12 px).
pub(crate) const NAV_PADDING: f32 = 10.0;

/// The space around the count in a pill of a page tab.
pub(crate) const PILL_PADDING: Vec2 = Vec2::new(7.0, 1.0);

/// Text sizes: body text and buttons (Scry: 14 px), help lines and small text (Scry: 0.82 em),
/// badges (Scry: 0.75 em), monospace, the page title (Scry: 1.3 em) and section titles (Scry:
/// 1.05 em).
pub(crate) const BODY_SIZE: f32 = 14.0;
pub(crate) const SMALL_SIZE: f32 = 12.0;
pub(crate) const BADGE_SIZE: f32 = 10.5;
pub(crate) const MONOSPACE_SIZE: f32 = 13.0;
pub(crate) const HEADING_SIZE: f32 = 20.0;
pub(crate) const SECTION_SIZE: f32 = 15.0;

/// The title of a folding section (an accordion, a card of a list): as large as a section title
/// and semibold, so that it stands out from the labels of the fields; its arrow
/// ([`paint_accordion_chevron`]) is [`ACCORDION_CHEVRON`] wide.
pub(crate) const ACCORDION_SIZE: f32 = SECTION_SIZE;
pub(crate) const ACCORDION_CHEVRON: f32 = 10.0;

/// The required mark after the label of a field: a small "*" in the colour of errors.
pub(crate) const REQUIRED_SIZE: f32 = SMALL_SIZE;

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

/// The highlighter in the dark theme: muted, mostly grey.
const DARK_SYNTAX: Syntax = Syntax {
    comment: Color32::from_rgb(0x8f, 0x8f, 0x8f),
    header: Color32::from_rgb(0xa9, 0xbc, 0xd6),
    key: Color32::from_rgb(0xed, 0xed, 0xed),
    string: Color32::from_rgb(0xb8, 0xc9, 0xa3),
    other: Color32::from_rgb(0xcf, 0xcf, 0xcf),
};

/// The highlighter in the light theme.
const LIGHT_SYNTAX: Syntax = Syntax {
    comment: Color32::from_rgb(0x66, 0x66, 0x66),
    header: Color32::from_rgb(0x2f, 0x4f, 0x7a),
    key: Color32::from_rgb(0x16, 0x16, 0x16),
    string: Color32::from_rgb(0x3d, 0x6b, 0x2a),
    other: Color32::from_rgb(0x3a, 0x3a, 0x3a),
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
    let mix = |c: u8, b: u8| (f32::from(c) + f32::from(b) * (1.0 - a)).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(mix(c.r(), bg.r()), mix(c.g(), bg.g()), mix(c.b(), bg.b()))
}

/// The contrast ratio (WCAG 2) of `fg` drawn over the opaque `bg`.
pub(crate) fn contrast(fg: Color32, bg: Color32) -> f64 {
    let (a, b) = (luminance(over(fg, bg)), luminance(bg));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The text colour with the better contrast on `fill`: almost black or white (Scry's
/// `contrastText`, which picks by luminance and gives white 2.8:1 on the dark theme's error
/// colour).
pub(crate) fn text_on(fill: Color32) -> Color32 {
    let dark = Color32::from_rgb(0x11, 0x11, 0x11);
    if contrast(dark, fill) > contrast(Color32::WHITE, fill) { dark } else { Color32::WHITE }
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
    // Only floating windows have a shadow (Scry: `0 18px 48px`), weaker in egui: dialogs, and
    // a smaller one for menus and the lists of combo boxes.
    v.window_shadow = Shadow { offset: [0, 10], blur: 28, spread: 0, color: p.shadow };
    v.popup_shadow = Shadow { offset: [0, 6], blur: 16, spread: 0, color: p.shadow };
    v.interact_cursor = Some(egui::CursorIcon::PointingHand);
    // The accent marks selected entries and the focus (Scry: a 2 px accent outline; egui draws
    // it on the edge of a text field, without Scry's 1 px gap).
    v.selection.bg_fill = p.border_strong;
    v.selection.stroke = Stroke::new(2.0_f32, p.accent_fg);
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
    // An open combo box or menu has the focus outline; egui draws a focused button or combo box
    // as `active`.
    w.open = widget(f.fill, p.accent_fg, p.widget_text, 1.0);
    w.active.bg_stroke.width = FOCUS_WIDTH;
    w.open.bg_stroke.width = FOCUS_WIDTH;
    // The rail of sliders and egui's own check boxes use `bg_fill`: the edge colour keeps them
    // visible.
    w.inactive.bg_fill = f.border;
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

/// Sets the styles of both themes (the window follows the Windows setting) and the built-in
/// fonts with the family of titles ([`install_fonts`] replaces them with the Windows fonts).
pub(crate) fn install(ctx: &egui::Context) {
    for theme in [Theme::Dark, Theme::Light] {
        ctx.style_mut_of(theme, |style| *style = styled(style.clone(), theme));
    }
    ctx.set_fonts(font_definitions(UiFonts::default()));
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

/// The two lines of a chevron of `width` around `center` that points right at `openness` 0 and
/// down at 1 (`down`: it turns from down at 0 to up at 1 instead).
fn chevron_points(center: egui::Pos2, width: f32, openness: f32, down: bool) -> Vec<egui::Pos2> {
    let half = width / 2.0;
    // A "v" pointing down, turned around its centre.
    let v = [egui::vec2(-half, -half / 2.0), egui::vec2(0.0, half / 2.0), egui::vec2(half, -half / 2.0)];
    let angle = if down { openness * std::f32::consts::PI } else { (openness - 1.0) * std::f32::consts::FRAC_PI_2 };
    let rot = egui::emath::Rot2::from_angle(angle);
    v.iter().map(|p| center + rot * *p).collect()
}

/// Paints the arrow of a folding section: a chevron in the colour of text that points right
/// when the section is closed and down when it is open (Scry's `details` arrow). The signature
/// is the one of [`egui::CollapsingHeader::icon`].
pub(crate) fn paint_accordion_chevron(ui: &mut egui::Ui, openness: f32, response: &egui::Response) {
    let color = of(theme_of(ui.visuals())).text;
    let points = chevron_points(response.rect.center(), ACCORDION_CHEVRON, openness, false);
    ui.painter().add(epaint::PathShape::line(points, Stroke::new(1.75_f32, color)));
}

/// Paints the arrow of a button that shows more options below it: down when they are hidden, up
/// when they are shown.
pub(crate) fn paint_toggle_chevron(painter: &egui::Painter, center: egui::Pos2, open: bool, color: Color32) {
    let points = chevron_points(center, CHEVRON_WIDTH, if open { 1.0 } else { 0.0 }, true);
    painter.add(epaint::PathShape::line(points, Stroke::new(1.5_f32, color)));
}

// ---------------------------------------------------------------------------------------------
// Font.
// ---------------------------------------------------------------------------------------------

/// The font files of text, tried in this order in the Windows font folder: Segoe UI Variable
/// (its default instance is the "Text" optical size at regular weight, Scry's
/// `Segoe UI Variable Text`), then Segoe UI. The fonts are read at run time and never shipped
/// with Tessera (licence).
pub(crate) const UI_FONT_FILES: [&str; 2] = ["SegUIVar.ttf", "segoeui.ttf"];

/// The font file of monospace text (the TOML editor, commands, keys): Cascadia Mono (Scry's
/// `--font-mono`; regular weight is its default instance).
pub(crate) const MONOSPACE_FONT_FILES: [&str; 1] = ["CascadiaMono.ttf"];

/// The font file of page and section titles: Segoe UI Semibold (Scry: weight 600). egui draws
/// only the default instance of a variable font, so labels stay at regular weight (Scry: 500).
pub(crate) const SEMIBOLD_FONT_FILES: [&str; 1] = ["seguisb.ttf"];

/// The family of titles: [`SEMIBOLD_FONT_FILES`], else the font of text.
pub(crate) fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

/// The family of titles where it is defined ([`install`]), else that of proportional text: egui
/// stops at a family it does not know.
pub(crate) fn title_family(ui: &egui::Ui) -> FontFamily {
    let family = semibold();
    if ui.fonts(|f| f.definitions().families.contains_key(&family)) { family } else { FontFamily::Proportional }
}

/// The font folder of Windows (`%WINDIR%\Fonts`).
pub(crate) fn windows_font_dir() -> PathBuf {
    std::env::var_os("WINDIR").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from).join("Fonts")
}

/// The first of `files` in `dir` that is a TrueType font, with its name and content; `None` when
/// there is none (the built-in font is used then).
pub(crate) fn read_font(dir: &Path, files: &[&'static str]) -> Option<(&'static str, Vec<u8>)> {
    files.iter().find_map(|name| {
        let bytes = std::fs::read(dir.join(name)).ok()?;
        is_font(&bytes).then_some((*name, bytes))
    })
}

/// The first of [`UI_FONT_FILES`] in `dir` ([`read_font`]).
pub(crate) fn read_ui_font(dir: &Path) -> Option<(&'static str, Vec<u8>)> {
    read_font(dir, &UI_FONT_FILES)
}

/// The Windows fonts found: name and content of each.
#[derive(Debug, Default)]
pub(crate) struct UiFonts {
    pub text: Option<(&'static str, Vec<u8>)>,
    pub monospace: Option<(&'static str, Vec<u8>)>,
    pub semibold: Option<(&'static str, Vec<u8>)>,
}

impl UiFonts {
    /// Reads the fonts from `dir`.
    pub(crate) fn read(dir: &Path) -> Self {
        Self {
            text: read_ui_font(dir),
            monospace: read_font(dir, &MONOSPACE_FONT_FILES),
            semibold: read_font(dir, &SEMIBOLD_FONT_FILES),
        }
    }
}

/// Whether egui can read `bytes` as a font: every table lies inside the file, and the parser
/// egui reads fonts with (ab_glyph, the same version) accepts it, which needs valid `head`,
/// `hhea` and `maxp` tables. egui stops the program at a font it cannot read, so such a file is
/// skipped instead.
fn is_font(bytes: &[u8]) -> bool {
    use ab_glyph::Font as _;
    if !tables_inside(bytes) {
        return false;
    }
    ab_glyph::FontRef::try_from_slice_and_index(bytes, 0)
        .is_ok_and(|f| f.units_per_em().is_some_and(|u| u > 0.0) && f.height_unscaled() > 0.0)
}

/// Whether `bytes` start like a TrueType or OpenType font whose table directory has the tables
/// text needs and points inside the file (the parser reads most tables only when it needs them).
fn tables_inside(bytes: &[u8]) -> bool {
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
        if matches!(tag, b"cmap" | b"head" | b"hhea" | b"maxp") {
            found += 1;
        }
    }
    found == 4
}

/// Whether egui draws text with `fonts` without stopping: a frame of text in every family on a
/// context of its own (egui reads a font when its family is first used), which is dropped
/// afterwards. The last line of defence after [`is_font`]: a panic there never reaches the
/// window's context.
fn draws(fonts: &FontDefinitions) -> bool {
    let trial = egui::Context::default();
    trial.set_fonts(fonts.clone());
    let families: Vec<FontFamily> = fonts.families.keys().cloned().collect();
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = trial.run(egui::RawInput::default(), |c| {
            egui::CentralPanel::default().show(c, |ui| {
                for family in &families {
                    ui.label(egui::RichText::new("Tessera 0123 ⛔").family(family.clone()));
                }
            });
        });
    }))
    .is_ok()
}

/// egui's fonts with the fonts found as the first font of their family; the built-in fonts stay
/// behind them for the symbols they lack (⛔, ⏺, emoji). The family of titles
/// ([`semibold`]) is always there: the semibold font, then the fonts of text.
pub(crate) fn font_definitions(found: UiFonts) -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let mut first = |family: FontFamily, font: Option<(&str, Vec<u8>)>| {
        if let Some((name, bytes)) = font {
            fonts.font_data.insert(name.to_owned(), Arc::new(FontData::from_owned(bytes)));
            fonts.families.entry(family).or_default().insert(0, name.to_owned());
        }
    };
    first(FontFamily::Proportional, found.text);
    first(FontFamily::Monospace, found.monospace);
    let text = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    fonts.families.insert(semibold(), text);
    if let Some((name, bytes)) = found.semibold {
        fonts.font_data.insert(name.to_owned(), Arc::new(FontData::from_owned(bytes)));
        fonts.families.entry(semibold()).or_default().insert(0, name.to_owned());
    }
    fonts
}

/// Reads the fonts of the interface from `dir` (once, at the start) and gives them to egui;
/// without them the built-in fonts stay. Returns whether the font of text was found.
pub(crate) fn install_fonts(ctx: &egui::Context, dir: &Path) -> bool {
    let fonts = UiFonts::read(dir);
    let names = [&fonts.text, &fonts.monospace, &fonts.semibold].map(|f| f.as_ref().map(|(name, _)| *name));
    match names[0] {
        Some(_) => tracing::debug!(fonts = ?names, "the settings use the Windows fonts"),
        None => tracing::info!(dir = %dir.display(), "no Segoe UI font found; the settings use the built-in font"),
    }
    let found = fonts.text.is_some();
    let definitions = font_definitions(fonts);
    if !draws(&definitions) {
        tracing::warn!(fonts = ?names, "egui cannot draw with the Windows fonts; the settings use the built-in font");
        ctx.set_fonts(font_definitions(UiFonts::default()));
        return false;
    }
    ctx.set_fonts(definitions);
    found
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use eframe::egui::Slider;

    use super::super::widgets;
    use super::*;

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
                ("values that are not set, placeholders", p.unset),
                ("secondary text", p.weak),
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
            // A value that is not set is drawn in the weak colour in combo boxes, buttons and
            // number fields as well (4.5:1, not only the 3:1 of disabled text).
            let c = contrast(v.weak_text_color(), v.widgets.inactive.weak_bg_fill);
            assert!(c >= 4.5, "{theme:?}: an unset value in a combo box or button: {c:.2}:1");
            // `RichText::weak` keeps its colour under the pointer and while pressed.
            let c = contrast(v.weak_text_color(), v.widgets.hovered.weak_bg_fill);
            assert!(c >= 4.5, "{theme:?}: an unset value under the pointer: {c:.2}:1");
            let c = contrast(v.weak_text_color(), v.widgets.active.weak_bg_fill);
            assert!(c >= 3.0, "{theme:?}: an unset value while pressed: {c:.2}:1");
            for (state, w) in [("inactive", &v.widgets.inactive), ("hovered", &v.widgets.hovered)] {
                let c = contrast(w.fg_stroke.color, w.weak_bg_fill);
                assert!(c >= 4.5, "{theme:?}: the text of a {state} combo box or button: {c:.2}:1");
                let disabled = w.fg_stroke.color.gamma_multiply(v.disabled_alpha());
                let bg = over(w.weak_bg_fill.gamma_multiply(v.disabled_alpha()), page);
                let c = contrast(disabled, bg);
                assert!(c >= 3.0, "{theme:?}: the text of a disabled {state} widget: {c:.2}:1");
            }
            // Tiles, tabs and list entries under the pointer or selected: every text level.
            for (what, fg) in [("text", p.text), ("secondary text", p.weak), ("an unset value", p.unset)] {
                for (on, bg) in [("hovered tile", p.surface_hover), ("selected entry", p.selected)] {
                    let c = contrast(fg, bg);
                    assert!(c >= 4.5, "{theme:?}: {what} on a {on}: {c:.2}:1");
                }
            }
            // The text of Save and the outline of a chosen tile.
            let c = contrast(p.on_accent, p.primary_hover);
            assert!(c >= 4.5, "{theme:?}: Save under the pointer: {c:.2}:1");
            for (on, bg) in [("page", page), ("card", p.surface)] {
                let c = contrast(p.accent_fg, bg);
                assert!(c >= 3.0, "{theme:?}: the outline of a chosen tile on the {on}: {c:.2}:1");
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
            // A ticked check box, the edge of an empty one and the focus outline stand out from
            // the page, a text field and a card (3:1, WCAG 1.4.11).
            let marks =
                [("ticked check box", p.accent), ("empty check box", p.weak), ("focus", v.selection.stroke.color)];
            for (what, fg) in marks {
                for (on, bg) in [("page", page), ("text field", field), ("card", p.surface)] {
                    let c = contrast(fg, bg);
                    assert!(c >= 3.0, "{theme:?}: the {what} on the {on}: {c:.2}:1");
                }
            }
            let c = contrast(p.on_accent, p.accent);
            assert!(c >= 3.0, "{theme:?}: the tick of a check box: {c:.2}:1");
            // The pills of the navigation (counts of findings).
            for (what, fill) in [("errors", p.error), ("warnings", p.warning)] {
                let c = contrast(text_on(fill), fill);
                assert!(c >= 4.5, "{theme:?}: the count of {what} in the navigation: {c:.2}:1");
            }
            // Danger buttons: the colour of errors on the fill of a field (also under the pointer).
            let c = contrast(p.error, form_of(theme).fill);
            assert!(c >= 4.5, "{theme:?}: the text of a danger button: {c:.2}:1");
            // Information (notices are drawn on the fill of popups).
            for (on, bg) in [("page", page), ("card", p.surface), ("notice", popup)] {
                let c = contrast(p.info, bg);
                assert!(c >= 4.5, "{theme:?}: information on the {on}: {c:.2}:1");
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

    /// Combo boxes, text fields, drag values, sliders, buttons and check boxes are as high as each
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
                        heights.push(("check box", widgets::checkbox(ui, &mut on, "On").rect.height()));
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
        install(&ctx);
        assert!(install_fonts(&ctx, &dir));
        let mut heights = Vec::new();
        for _ in 0..2 {
            heights.clear();
            let _ = ctx.run(egui::RawInput::default(), |c| {
                egui::CentralPanel::default().show(c, |ui| {
                    widgets::page_title(ui, "General", Some("Semibold title"));
                    let mut text = "Tessera".to_owned();
                    let mut code = "focus left".to_owned();
                    heights.push(ui.add(widgets::field(&mut text)).rect.height());
                    let mono = widgets::field(&mut code).font(egui::TextStyle::Monospace);
                    heights.push(ui.add(mono).rect.height());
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

        // No file: egui's fonts, and titles in the font of text.
        assert!(read_ui_font(&dir).is_none());
        let found = UiFonts::read(&dir);
        assert!(found.text.is_none() && found.monospace.is_none() && found.semibold.is_none());
        let fonts = font_definitions(found);
        assert_eq!(fonts.families[&FontFamily::Proportional], default.families[&FontFamily::Proportional]);
        assert_eq!(fonts.families[&FontFamily::Monospace], default.families[&FontFamily::Monospace]);
        assert_eq!(fonts.families[&semibold()], default.families[&FontFamily::Proportional]);
        assert_eq!(fonts.font_data.keys().collect::<Vec<_>>(), default.font_data.keys().collect::<Vec<_>>());
        let ctx = egui::Context::default();
        install(&ctx);
        assert!(!install_fonts(&ctx, &dir));
        let _ = ctx.run(egui::RawInput::default(), |c| {
            egui::CentralPanel::default().show(c, |ui| {
                widgets::page_title(ui, "General", None);
                ui.label(egui::RichText::new("code").monospace());
            });
        });

        // A file that is no font.
        std::fs::write(dir.join(UI_FONT_FILES[0]), b"not a font").unwrap();
        assert!(read_ui_font(&dir).is_none());

        // A valid font (egui's own, on every system): the second name is used when the first is
        // damaged, and it comes first in proportional text and in titles; monospace text keeps
        // egui's font without Cascadia Mono. egui draws with it.
        let font = valid_font();
        std::fs::write(dir.join(UI_FONT_FILES[1]), &font).unwrap();
        std::fs::write(dir.join(SEMIBOLD_FONT_FILES[0]), &font).unwrap();
        let found = UiFonts::read(&dir);
        assert_eq!(found.text.as_ref().map(|(name, _)| *name), Some(UI_FONT_FILES[1]));
        assert!(found.monospace.is_none());
        let fonts = font_definitions(found);
        assert_eq!(fonts.families[&FontFamily::Proportional][0], UI_FONT_FILES[1]);
        assert_eq!(fonts.families[&FontFamily::Proportional][1..], default.families[&FontFamily::Proportional][..]);
        assert_eq!(fonts.families[&FontFamily::Monospace], default.families[&FontFamily::Monospace]);
        assert_eq!(fonts.families[&semibold()][..2], [SEMIBOLD_FONT_FILES[0], UI_FONT_FILES[1]]);
        assert!(draws(&fonts));
        let ctx = egui::Context::default();
        install(&ctx);
        assert!(install_fonts(&ctx, &dir));
        assert!(draw_text(&ctx).is_ok());

        // Cascadia Mono comes first in monospace text.
        std::fs::write(dir.join(MONOSPACE_FONT_FILES[0]), &font).unwrap();
        let fonts = font_definitions(UiFonts::read(&dir));
        assert_eq!(fonts.families[&FontFamily::Monospace][0], MONOSPACE_FONT_FILES[0]);
        assert_eq!(fonts.families[&FontFamily::Monospace][1..], default.families[&FontFamily::Monospace][..]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// egui's own proportional font: a valid TrueType file on every system.
    fn valid_font() -> Vec<u8> {
        FontDefinitions::default().font_data["Ubuntu-Light"].font.to_vec()
    }

    /// The table record `tag` of a TrueType file: the offset of its record, its offset and length.
    fn table(bytes: &[u8], tag: &[u8; 4]) -> (usize, usize, usize) {
        let n = usize::from(u16::from_be_bytes([bytes[4], bytes[5]]));
        let be = |at: usize| u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]) as usize;
        (0..n).map(|i| 12 + 16 * i).find(|r| &bytes[*r..*r + 4] == tag).map(|r| (r, be(r + 8), be(r + 12))).unwrap()
    }

    /// A frame with text in every family (egui reads fonts when a family is first used); `Err`
    /// when egui stopped.
    fn draw_text(ctx: &egui::Context) -> std::thread::Result<()> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = ctx.run(egui::RawInput::default(), |c| {
                egui::CentralPanel::default().show(c, |ui| {
                    widgets::page_title(ui, "General", Some("Tessera"));
                    ui.label("Tessera");
                    ui.label(egui::RichText::new("focus left").monospace());
                });
            });
        }))
    }

    /// P6v10-N1: a font file with a damaged table (zeros after a bad sector), tables that are
    /// too short, a table outside the file or a cut file is skipped, so that egui never stops
    /// at the first frame; the app falls back to egui's fonts.
    #[test]
    fn a_damaged_font_is_skipped() {
        let valid = valid_font();
        let zeroed = |tag: &[u8; 4]| {
            let mut bytes = valid.clone();
            let (_, offset, len) = table(&bytes, tag);
            bytes[offset..offset + len].fill(0);
            bytes
        };
        let moved = {
            let mut bytes = valid.clone();
            let (record, _, _) = table(&bytes, b"head");
            let past = u32::try_from(bytes.len()).unwrap().to_be_bytes();
            bytes[record + 8..record + 12].copy_from_slice(&past);
            bytes
        };
        let mut short = vec![0, 1, 0, 0, 0, 4, 0, 0, 0, 0, 0, 0];
        for tag in [b"cmap", b"head", b"hhea", b"maxp"] {
            short.extend_from_slice(tag);
            short.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 4]);
        }
        // (what, whether the file is skipped). A zeroed `hhea` is read (the parser takes the
        // metrics of `OS/2`), and egui draws with it.
        let cases = [
            ("head zeroed", zeroed(b"head"), true),
            ("hhea zeroed", zeroed(b"hhea"), false),
            ("maxp zeroed", zeroed(b"maxp"), true),
            ("tables too short", short, true),
            ("head outside the file", moved, true),
            ("cut in half", valid[..valid.len() / 2].to_vec(), true),
        ];
        let dir = std::env::temp_dir().join(format!("tessera-settings-damaged-fonts-{}", std::process::id()));
        for (what, bytes, skipped) in cases {
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            for file in [UI_FONT_FILES[0], MONOSPACE_FONT_FILES[0], SEMIBOLD_FONT_FILES[0]] {
                std::fs::write(dir.join(file), &bytes).unwrap();
            }
            assert_eq!(read_ui_font(&dir).is_none(), skipped, "{what}");
            let ctx = egui::Context::default();
            install(&ctx);
            assert_eq!(install_fonts(&ctx, &dir), !skipped, "{what}");
            assert!(draw_text(&ctx).is_ok(), "{what}: egui stopped");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The last line of defence: fonts egui cannot draw with are found on a context of their
    /// own, without touching the window's.
    #[test]
    fn fonts_egui_cannot_draw_with_are_found() {
        assert!(draws(&FontDefinitions::default()));
        let mut junk = FontDefinitions::default();
        junk.font_data.insert("junk".into(), Arc::new(FontData::from_owned(b"junk".to_vec())));
        junk.families.entry(FontFamily::Proportional).or_default().insert(0, "junk".into());
        assert!(!draws(&junk));
    }
}
