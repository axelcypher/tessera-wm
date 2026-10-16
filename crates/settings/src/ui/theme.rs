//! The look of the settings app in the light and the dark theme, in one place: the colours of
//! text, weak text (hints, ⓘ, "not set", placeholders), findings (errors, warnings, success)
//! and the sizes of the input widgets.
//!
//! Every text colour has a contrast of at least 4.5:1 (WCAG 2, level AA) against the backgrounds
//! it is drawn on (the page, a text field, a combo box or button, a selected entry), and the text
//! of a disabled widget at least 3:1 (the test `text_has_enough_contrast_in_both_themes`).
//! egui's own defaults miss that for weak text (about 2.6:1 in the dark theme, 3:1 in the light
//! one) and for links in the light theme, and the former fixed colours of findings missed it in
//! the light theme (a warning had 2.4:1).
//!
//! Combo boxes, text fields, drag values, sliders and buttons have the same height
//! ([`INPUT_HEIGHT`]).
//!
//! The colours of findings depend on the theme, so they are read through [`palette`], which
//! follows the theme of the frame being drawn ([`follow`], called at the start of every frame;
//! egui draws on one thread).

use std::cell::Cell;

use eframe::egui::{self, Color32, Style, Theme};

/// The colours of one theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Palette {
    /// Normal text (labels, values).
    pub text: Color32,
    /// The text of buttons and combo boxes.
    pub widget_text: Color32,
    /// Weak text: hints, ⓘ, "not set", placeholders of text fields.
    pub weak: Color32,
    /// Errors.
    pub error: Color32,
    /// Warnings (and "not in the list", "Set, but not used").
    pub warning: Color32,
    /// Success.
    pub ok: Color32,
    /// Links.
    pub link: Color32,
}

/// The dark theme (egui's backgrounds: page 27, text fields 10, widgets 60).
pub(crate) const DARK: Palette = Palette {
    text: Color32::from_gray(200),
    widget_text: Color32::from_gray(215),
    weak: Color32::from_gray(150),
    error: Color32::from_rgb(0xff, 0x6b, 0x6b),
    warning: Color32::from_rgb(0xf0, 0xb4, 0x29),
    ok: Color32::from_rgb(0x4c, 0xc7, 0x6a),
    link: Color32::from_rgb(90, 170, 255),
};

/// The light theme (egui's backgrounds: page 248, text fields 255, widgets 230).
pub(crate) const LIGHT: Palette = Palette {
    text: Color32::from_gray(40),
    widget_text: Color32::from_gray(30),
    weak: Color32::from_gray(95),
    error: Color32::from_rgb(0xb3, 0x26, 0x1e),
    warning: Color32::from_rgb(0x8a, 0x5a, 0x00),
    ok: Color32::from_rgb(0x1e, 0x7a, 0x34),
    link: Color32::from_rgb(0, 90, 170),
};

/// The colours of the TOML highlighter of the text editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Syntax {
    pub comment: Color32,
    pub header: Color32,
    pub key: Color32,
    pub string: Color32,
    pub other: Color32,
}

/// The highlighter in the dark theme.
const DARK_SYNTAX: Syntax = Syntax {
    comment: Color32::from_rgb(0x7f, 0x84, 0x9c),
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

/// The height of every input widget: combo boxes, text fields, drag values, sliders, buttons. A
/// single-line text field is a row of body text (15 px) with 2 px above and below it, and egui
/// has no setting for that margin; the other widgets get its height (egui: 18 px).
pub(crate) const INPUT_HEIGHT: f32 = 19.0;

/// The opacity of a disabled widget (egui: 0.5, which leaves less than 3:1 for its text).
const DISABLED_ALPHA: f32 = 0.7;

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

/// `style` with the colours of `theme` and the common sizes.
pub(crate) fn styled(mut style: Style, theme: Theme) -> Style {
    let p = of(theme);
    let v = &mut style.visuals;
    v.override_text_color = None;
    v.widgets.noninteractive.fg_stroke.color = p.text;
    for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.fg_stroke.color = p.widget_text;
    }
    v.weak_text_color = Some(p.weak);
    v.error_fg_color = p.error;
    v.warn_fg_color = p.warning;
    v.hyperlink_color = p.link;
    v.disabled_alpha = DISABLED_ALPHA;
    let s = &mut style.spacing;
    s.interact_size.y = INPUT_HEIGHT;
    // Buttons and combo boxes as high as a text field: the text plus 2 px above and below.
    s.button_padding.y = 2.0;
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

#[cfg(test)]
mod tests {
    use eframe::egui::{Slider, TextEdit};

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

    /// Every text colour against every background it is drawn on, in both themes: at least
    /// 4.5:1, and 3:1 for the text of disabled widgets.
    #[test]
    fn text_has_enough_contrast_in_both_themes() {
        for theme in [Theme::Dark, Theme::Light] {
            let visuals = if theme == Theme::Dark { egui::Visuals::dark() } else { egui::Visuals::light() };
            let style = styled(Style { visuals, ..Style::default() }, theme);
            let v = &style.visuals;
            let p = of(theme);
            let page = v.panel_fill;
            let field = v.text_edit_bg_color();
            let popup = v.window_fill;
            let plain = [
                ("text", v.text_color()),
                ("weak text (hints, ⓘ, not set, placeholders)", v.weak_text_color()),
                ("errors", v.error_fg_color),
                ("warnings, not in the list", v.warn_fg_color),
                ("success", p.ok),
                ("links", v.hyperlink_color),
            ];
            for (what, fg) in plain {
                for (on, bg) in [("page", page), ("text field", field), ("list of a combo box", popup)] {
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

    /// Combo boxes, text fields, drag values, sliders and buttons are as high as each other.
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
                        let mut n = 1.0_f32;
                        let mut sel = 0;
                        heights.push(("text field", ui.add(TextEdit::singleline(&mut text)).rect.height()));
                        heights.push(("drag value", ui.add(egui::DragValue::new(&mut n)).rect.height()));
                        heights.push(("slider", ui.add(Slider::new(&mut n, 0.0..=2.0)).rect.height()));
                        heights.push(("button", ui.button("Remove").rect.height()));
                        let combo = egui::ComboBox::from_id_salt("c").selected_text("not set").show_ui(ui, |ui| {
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
            assert!((first - INPUT_HEIGHT).abs() <= 1.0, "{heights:?}");
            follow(&ctx);
            assert_eq!(*palette(), *of(theme), "the palette follows the theme of the frame");
        }
    }
}
