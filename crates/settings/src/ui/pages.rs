//! The pages of the sidebar and the simple ones that are mostly generic.

use eframe::egui::{RichText, Ui};

use crate::keypath::KeyPath;
use crate::strings as s;

use super::generic;
use super::widgets::{self, Action, Ctx};
use crate::worker::Job;

/// A page of the sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Page {
    General,
    Layout,
    Monitors,
    Rules,
    Hotkeys,
    Appearance,
    Bar,
    Wallpaper,
    Rgb,
    Daemon,
    Other,
    All,
    Advanced,
}

impl Page {
    pub(crate) const ALL: [Self; 13] = [
        Self::General,
        Self::Layout,
        Self::Monitors,
        Self::Rules,
        Self::Hotkeys,
        Self::Appearance,
        Self::Bar,
        Self::Wallpaper,
        Self::Rgb,
        Self::Daemon,
        Self::Other,
        Self::All,
        Self::Advanced,
    ];

    pub(crate) const fn title(self) -> &'static str {
        match self {
            Self::General => s::PAGE_GENERAL,
            Self::Layout => s::PAGE_LAYOUT,
            Self::Monitors => s::PAGE_MONITORS,
            Self::Rules => s::PAGE_RULES,
            Self::Hotkeys => s::PAGE_HOTKEYS,
            Self::Appearance => s::PAGE_APPEARANCE,
            Self::Bar => s::PAGE_BAR,
            Self::Wallpaper => s::PAGE_WALLPAPER,
            Self::Rgb => s::PAGE_RGB,
            Self::Daemon => s::PAGE_DAEMON,
            Self::Other => s::PAGE_OTHER,
            Self::All => s::PAGE_ALL,
            Self::Advanced => s::PAGE_ADVANCED,
        }
    }

    /// The command line name (`--page`).
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::General => "general",
            Self::Layout => "layout",
            Self::Monitors => "monitors",
            Self::Rules => "rules",
            Self::Hotkeys => "hotkeys",
            Self::Appearance => "appearance",
            Self::Bar => "bar",
            Self::Wallpaper => "wallpaper",
            Self::Rgb => "rgb",
            Self::Daemon => "daemon",
            Self::Other => "other",
            Self::All => "all",
            Self::Advanced => "advanced",
        }
    }

    pub(crate) fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.name().eq_ignore_ascii_case(name.trim()))
    }

    /// The top level sections edited on this page.
    pub(crate) const fn sections(self) -> &'static [&'static str] {
        match self {
            Self::General => &["general"],
            Self::Layout => &["layout", "layouts", "scratchpad"],
            Self::Monitors => &["monitors"],
            Self::Rules => &["rules"],
            Self::Hotkeys => &["hotkeys"],
            Self::Appearance => &["border", "transparency", "animation", "stackbar"],
            Self::Bar => &["bar"],
            Self::Wallpaper => &["wallpaper"],
            Self::Rgb => &["rgb"],
            Self::Daemon => &["daemon"],
            Self::Other | Self::All => &[],
            Self::Advanced => &[""],
        }
    }

    /// The page that edits `path`.
    pub(crate) fn for_path(path: &KeyPath) -> Self {
        let section = path.section().unwrap_or("");
        if path.to_string() == "general.default_workspaces"
            || path.starts_with(&KeyPath::parse("general.default_workspaces"))
        {
            return Self::Monitors;
        }
        Self::ALL.into_iter().find(|p| p.sections().contains(&section)).unwrap_or(Self::Other)
    }
}

/// Top level sections of the schema that no dedicated page covers (future keys).
pub(crate) fn uncovered_sections(ctx: &Ctx<'_>) -> Vec<String> {
    all_sections(ctx)
        .into_iter()
        .filter(|name| !Page::ALL.iter().any(|p| p.sections().contains(&name.as_str())))
        .collect()
}

/// All top level sections in declaration order.
pub(crate) fn all_sections(ctx: &Ctx<'_>) -> Vec<String> {
    let schema = ctx.doc.schema_arc();
    let names: Vec<&str> = match schema.root().kind() {
        crate::schema::Kind::Object { fields, .. } => fields.iter().map(|(n, _)| *n).collect(),
        _ => Vec::new(),
    };
    ctx.doc.field_order(&KeyPath::root(), &names)
}

pub(crate) fn general(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    widgets::heading(
        ui,
        s::PAGE_GENERAL,
        Some("How windows are hidden, focused and placed. Hover a setting for its description."),
    );
    generic::section(ui, ctx, &KeyPath::parse("general"), &["default_workspaces"]);
    widgets::hint(ui, "The default workspace names are edited on the Monitors & workspaces page.");
}

pub(crate) fn layout(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    widgets::heading(ui, "Layout & gaps", Some("The default layout, the gaps between windows and the layout cycle."));
    generic::section(ui, ctx, &KeyPath::parse("layout"), &[]);
    widgets::heading(
        ui,
        "Custom layouts",
        Some("Column layouts referenced as custom:<name> (komorebi compatible). Add one by name below."),
    );
    generic::section(ui, ctx, &KeyPath::parse("layouts"), &[]);
    widgets::heading(ui, "Scratchpad", Some("Size of the scratchpad window."));
    generic::section(ui, ctx, &KeyPath::parse("scratchpad"), &[]);
}

pub(crate) fn appearance(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    for (section, title, intro) in [
        ("border", "Borders", "Focus borders around windows (system colours on Windows 11 or an overlay)."),
        ("transparency", "Transparency", "Make unfocused windows translucent."),
        ("animation", "Animation", "Animate window movements."),
        ("stackbar", "Stackbar", "Tabs above stacked containers."),
    ] {
        widgets::heading(ui, title, Some(intro));
        generic::section(ui, ctx, &KeyPath::root().key(section), &[]);
        ui.separator();
    }
}

pub(crate) fn daemon(ui: &mut Ui, ctx: &mut Ctx<'_>, config_arg: Option<&std::path::Path>) {
    widgets::heading(ui, s::PAGE_DAEMON, Some("Process settings of tessera.exe: logging, session, tray, companions."));
    ui.group(|ui| {
        ui.horizontal(|ui| {
            super::status_badge(ui, ctx.live);
            let running = ctx.live.running();
            if ui.add_enabled(!running, eframe::egui::Button::new(s::START)).on_hover_text(s::START_HINT).clicked() {
                ctx.act(Action::Job(Job::StartDaemon { config: config_arg.map(std::path::Path::to_path_buf) }));
            }
            if ui.add_enabled(running, eframe::egui::Button::new(s::STOP)).on_hover_text(s::STOP_HINT).clicked() {
                ctx.act(Action::Job(Job::StopDaemon));
            }
            if ui.button(s::OPEN_LOGS).clicked() {
                ctx.act(Action::OpenPath(crate::backend::config::log_dir()));
            }
        });
    });
    ui.add_space(6.0);
    generic::section(ui, ctx, &KeyPath::parse("daemon"), &[]);
    let layers = ctx.doc.layers();
    if layers.defaults_file.is_some() || layers.policy_file.is_some() || !layers.notes.is_empty() {
        widgets::heading(ui, "Machine configuration", None);
        if let Some(p) = &layers.defaults_file {
            ui.label(format!("{} Machine defaults: {}", s::MACHINE, p.display()));
        }
        if let Some(p) = &layers.policy_file {
            ui.label(format!("{} Policy: {} ({} locked values)", s::LOCKED, p.display(), layers.locked.len()));
        }
        for n in &layers.notes {
            ui.label(RichText::new(n).color(widgets::WARNING));
        }
    }
}

pub(crate) fn other(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    widgets::heading(ui, s::PAGE_OTHER, Some("Settings without a dedicated page."));
    let sections = uncovered_sections(ctx);
    if sections.is_empty() {
        widgets::hint(ui, "Every setting has a dedicated page.");
    }
    generic::everything(ui, ctx, &sections);
}

pub(crate) fn all(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    widgets::heading(
        ui,
        s::PAGE_ALL,
        Some(
            "Every key of tessera.toml, generated from the configuration schema. Changes here are the same as on the other pages.",
        ),
    );
    let sections = all_sections(ctx);
    generic::everything(ui, ctx, &sections);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_names_and_paths() {
        for p in Page::ALL {
            assert_eq!(Page::parse(p.name()), Some(p));
        }
        assert_eq!(Page::parse("RULES"), Some(Page::Rules));
        assert_eq!(Page::parse("nope"), None);
        assert_eq!(Page::for_path(&KeyPath::parse("rules[3].exe")), Page::Rules);
        assert_eq!(Page::for_path(&KeyPath::parse("border.colors.single")), Page::Appearance);
        assert_eq!(Page::for_path(&KeyPath::parse("general.default_workspaces[1]")), Page::Monitors);
        assert_eq!(Page::for_path(&KeyPath::parse("general.resize_delta")), Page::General);
        assert_eq!(Page::for_path(&KeyPath::parse("future_section.x")), Page::Other);
        assert_eq!(Page::for_path(&KeyPath::root()), Page::Advanced);
    }
}
