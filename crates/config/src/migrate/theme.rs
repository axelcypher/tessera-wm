//! komorebi `theme` objects → Tessera colours.
//!
//! The four Catppuccin flavours are converted completely (border, stackbar and bar colours, with
//! komorebi's defaults for every colour the theme does not name). Base16 themes reference one of
//! hundreds of external colour schemes and are reported instead.

use serde_json::Value;
use tessera_core::Color;

use super::{MigrationReport, Obj};
use crate::Config;

/// Colour names of a Catppuccin palette, in the official order.
const NAMES: [&str; 26] = [
    "Rosewater",
    "Flamingo",
    "Pink",
    "Mauve",
    "Red",
    "Maroon",
    "Peach",
    "Yellow",
    "Green",
    "Teal",
    "Sky",
    "Sapphire",
    "Blue",
    "Lavender",
    "Text",
    "Subtext1",
    "Subtext0",
    "Overlay2",
    "Overlay1",
    "Overlay0",
    "Surface2",
    "Surface1",
    "Surface0",
    "Base",
    "Mantle",
    "Crust",
];

const MOCHA: [u32; 26] = [
    0xf5e0dc, 0xf2cdcd, 0xf5c2e7, 0xcba6f7, 0xf38ba8, 0xeba0ac, 0xfab387, 0xf9e2af, 0xa6e3a1, 0x94e2d5, 0x89dceb,
    0x74c7ec, 0x89b4fa, 0xb4befe, 0xcdd6f4, 0xbac2de, 0xa6adc8, 0x9399b2, 0x7f849c, 0x6c7086, 0x585b70, 0x45475a,
    0x313244, 0x1e1e2e, 0x181825, 0x11111b,
];
const MACCHIATO: [u32; 26] = [
    0xf4dbd6, 0xf0c6c6, 0xf5bde6, 0xc6a0f6, 0xed8796, 0xee99a0, 0xf5a97f, 0xeed49f, 0xa6da95, 0x8bd5ca, 0x91d7e3,
    0x7dc4e4, 0x8aadf4, 0xb7bdf8, 0xcad3f5, 0xb8c0e0, 0xa5adcb, 0x939ab7, 0x8087a2, 0x6e738d, 0x5b6078, 0x494d64,
    0x363a4f, 0x24273a, 0x1e2030, 0x181926,
];
const FRAPPE: [u32; 26] = [
    0xf2d5cf, 0xeebebe, 0xf4b8e4, 0xca9ee6, 0xe78284, 0xea999c, 0xef9f76, 0xe5c890, 0xa6d189, 0x81c8be, 0x99d1db,
    0x85c1dc, 0x8caaee, 0xbabbf1, 0xc6d0f5, 0xb5bfe2, 0xa5adce, 0x949cbb, 0x838ba7, 0x737994, 0x626880, 0x51576d,
    0x414559, 0x303446, 0x292c3c, 0x232634,
];
const LATTE: [u32; 26] = [
    0xdc8a78, 0xdd7878, 0xea76cb, 0x8839ef, 0xd20f39, 0xe64553, 0xfe640b, 0xdf8e1d, 0x40a02b, 0x179299, 0x04a5e5,
    0x209fb5, 0x1e66f5, 0x7287fd, 0x4c4f69, 0x5c5f77, 0x6c6f85, 0x7c7f93, 0x8c8fa1, 0x9ca0b0, 0xacb0be, 0xbcc0cc,
    0xccd0da, 0xeff1f5, 0xe6e9ef, 0xdce0e8,
];

/// A Catppuccin flavour.
#[derive(Debug, Clone, Copy)]
pub(super) struct Palette(&'static [u32; 26]);

impl Palette {
    fn by_name(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "mocha" => Some(Self(&MOCHA)),
            "macchiato" => Some(Self(&MACCHIATO)),
            "frappe" | "frappé" => Some(Self(&FRAPPE)),
            "latte" => Some(Self(&LATTE)),
            _ => None,
        }
    }

    /// A colour by its Catppuccin name (case-insensitive).
    pub(super) fn color(self, name: &str) -> Option<Color> {
        let i = NAMES.iter().position(|n| n.eq_ignore_ascii_case(name))?;
        let v = self.0[i];
        Some(Color::rgb((v >> 16) as u8, (v >> 8) as u8, v as u8))
    }
}

/// Reads `palette` and `name` of a theme object. Reports unsupported palettes.
fn palette(theme: &mut Obj<'_>, src: &'static str, report: &mut MigrationReport) -> Option<Palette> {
    let kind = theme.get("palette").and_then(Value::as_str).unwrap_or_default().to_owned();
    let name = theme.get("name").and_then(Value::as_str).unwrap_or_default().to_owned();
    if !kind.eq_ignore_ascii_case("catppuccin") {
        report.skipped(
            src,
            format!(
                "theme: the {kind} palette '{name}' is not converted; set [border.colors], [stackbar] and [bar] colours \
                 manually (Tessera's defaults are Catppuccin Mocha)"
            ),
        );
        return None;
    }
    let palette = Palette::by_name(&name);
    if palette.is_none() {
        report.skipped(src, format!("theme: unknown Catppuccin flavour '{name}'"));
    }
    palette
}

/// Resolves the colour named by `key` (or `default`) in the palette and stores it with `set`.
fn pick(
    theme: &mut Obj<'_>,
    palette: Palette,
    key: &str,
    default: &str,
    report: &mut MigrationReport,
    src: &'static str,
) -> Option<Color> {
    let name = theme.get(key).and_then(Value::as_str).unwrap_or(default).to_owned();
    let color = palette.color(&name);
    if color.is_none() {
        report.skipped(src, format!("theme.{key}: unknown Catppuccin colour '{name}'"));
    }
    color
}

/// Applies the `theme` of `komorebi.json` (borders and stackbar).
pub(super) fn apply_komorebi_theme(value: &Value, cfg: &mut Config, report: &mut MigrationReport, src: &'static str) {
    let Some(map) = value.as_object() else {
        report.skipped(src, format!("theme: expected an object, found {value}"));
        return;
    };
    let mut theme = Obj::new(map, "theme");
    let Some(palette) = palette(&mut theme, src, report) else {
        theme.mark_all();
        return;
    };
    // komorebi's defaults for colours the theme does not name.
    let targets: [(&str, &str, &mut Color); 8] = [
        ("single_border", "Blue", &mut cfg.border.colors.single),
        ("stack_border", "Green", &mut cfg.border.colors.stack),
        ("monocle_border", "Pink", &mut cfg.border.colors.monocle),
        ("floating_border", "Yellow", &mut cfg.border.colors.floating),
        ("unfocused_border", "Base", &mut cfg.border.colors.unfocused),
        ("stackbar_focused_text", "Green", &mut cfg.stackbar.focused_text),
        ("stackbar_unfocused_text", "Text", &mut cfg.stackbar.unfocused_text),
        ("stackbar_background", "Base", &mut cfg.stackbar.unfocused_background),
    ];
    for (key, default, slot) in targets {
        if let Some(c) = pick(&mut theme, palette, key, default, report, src) {
            *slot = c;
        }
    }
    if let Some(c) = pick(&mut theme, palette, "bar_accent", "Blue", report, src) {
        apply_bar_palette(cfg, palette, c);
    }
    if theme.take("unfocused_locked_border") {
        report.skipped(src, "theme.unfocused_locked_border: Tessera has no separate colour for locked containers");
    }
    report.migrated(src, "theme: Catppuccin colours → [border.colors], [stackbar] and [bar]");
    theme.finish(src, report);
}

/// Applies the `theme` of `komorebi.bar.json`.
pub(super) fn apply_bar_theme(value: &Value, cfg: &mut Config, report: &mut MigrationReport, src: &'static str) {
    let Some(map) = value.as_object() else {
        report.skipped(src, format!("theme: expected an object, found {value}"));
        return;
    };
    let mut theme = Obj::new(map, "theme");
    let Some(palette) = palette(&mut theme, src, report) else {
        theme.mark_all();
        return;
    };
    if let Some(c) = pick(&mut theme, palette, "accent", "Blue", report, src) {
        apply_bar_palette(cfg, palette, c);
        report.migrated(src, "theme: Catppuccin colours → [bar]");
    }
    theme.finish(src, report);
}

fn apply_bar_palette(cfg: &mut Config, palette: Palette, accent: Color) {
    let get = |name: &str| palette.color(name).unwrap_or(Color::WHITE);
    cfg.bar.accent = accent;
    cfg.bar.background = get("Base").with_alpha(cfg.bar.background.a);
    cfg.bar.foreground = get("Text");
    cfg.bar.muted = get("Overlay0");
    cfg.bar.border_color = get("Surface1");
    cfg.bar.warning_color = get("Yellow");
    cfg.bar.critical_color = get("Red");
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn catppuccin_themes_are_converted() {
        let mut cfg = Config::default();
        let mut report = MigrationReport::default();
        let theme = json!({"palette": "Catppuccin", "name": "Latte", "single_border": "Mauve", "bar_accent": "Peach"});
        apply_komorebi_theme(&theme, &mut cfg, &mut report, "komorebi.json");
        assert_eq!(cfg.border.colors.single, Color::rgb(0x88, 0x39, 0xef));
        assert_eq!(cfg.border.colors.stack, Color::rgb(0x40, 0xa0, 0x2b), "komorebi default: Green");
        assert_eq!(cfg.bar.accent, Color::rgb(0xfe, 0x64, 0x0b));
        assert_eq!(cfg.bar.background.a, crate::BarConfig::default().background.a, "bar alpha is kept");
        assert!(report.to_markdown().contains("Catppuccin colours"));
    }

    #[test]
    fn base16_and_unknown_names_are_reported() {
        let mut cfg = Config::default();
        let mut report = MigrationReport::default();
        apply_komorebi_theme(&json!({"palette": "Base16", "name": "Ashes"}), &mut cfg, &mut report, "komorebi.json");
        assert_eq!(cfg, Config::default());
        assert!(report.to_markdown().contains("Base16 palette 'Ashes' is not converted"));
        let mut report = MigrationReport::default();
        apply_komorebi_theme(
            &json!({"palette": "Catppuccin", "name": "Mocha", "single_border": "Purple", "extra": 1}),
            &mut cfg,
            &mut report,
            "komorebi.json",
        );
        let md = report.to_markdown();
        assert!(md.contains("unknown Catppuccin colour 'Purple'") && md.contains("theme.extra"), "{md}");
    }

    #[test]
    fn palettes_are_complete() {
        for name in ["mocha", "macchiato", "frappe", "latte"] {
            let p = Palette::by_name(name).unwrap();
            assert!(NAMES.iter().all(|n| p.color(n).is_some()));
        }
        assert_eq!(Palette::by_name("Mocha").unwrap().color("base"), Some(Color::rgb(0x1e, 0x1e, 0x2e)));
    }
}
