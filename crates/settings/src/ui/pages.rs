//! The pages of the sidebar and the simple ones that are mostly generic.

use eframe::egui::{RichText, Ui};

use crate::keypath::KeyPath;
use crate::strings as s;

use super::generic;
use super::theme;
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

    /// The groups of the sidebar with their pages, in the order of [`Page::ALL`].
    pub(crate) const GROUPS: [(&'static str, &'static [Self]); 4] = [
        (s::GROUP_WINDOWS, &[Self::General, Self::Layout, Self::Monitors, Self::Rules, Self::Hotkeys]),
        (s::GROUP_LOOK, &[Self::Appearance, Self::Bar, Self::Wallpaper, Self::Rgb]),
        (s::GROUP_SYSTEM, &[Self::Daemon, Self::Other]),
        (s::GROUP_FILE, &[Self::All, Self::Advanced]),
    ];

    pub(crate) fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.name().eq_ignore_ascii_case(name.trim()))
    }

    /// More words the search finds this page by.
    pub(crate) const fn keywords(self) -> &'static str {
        match self {
            Self::General => "focus mouse new windows floating hiding behaviour",
            Self::Layout => "gaps padding layout bsp columns rows scrolling scratchpad",
            Self::Monitors => "displays screens workspaces",
            Self::Rules => "rules placement float tile manage ignore applications windows community komorebi",
            Self::Hotkeys => "keyboard shortcuts bindings keys commands modes",
            Self::Appearance => "borders colours colors transparency animation stackbar tabs",
            Self::Bar => "status bar widgets clock tray",
            Self::Wallpaper => {
                "animated wallpapers shaders scenes parallax layers images desktop icons transparent hide"
            }
            Self::Rgb => "keyboard mouse lighting effects openrgb",
            Self::Daemon => {
                "logs logging session tray icon startup autostart sign in login boot notifications updates new version \
                 upgrade release"
            }
            Self::Other => "newer settings",
            Self::All => "every key schema",
            Self::Advanced => "text editor toml file raw",
        }
    }

    /// The top level sections edited on this page.
    pub(crate) const fn sections(self) -> &'static [&'static str] {
        match self {
            Self::General => &["general"],
            Self::Layout => &["layout", "layouts", "scratchpad"],
            Self::Monitors => &["monitors"],
            Self::Rules => &["rules", "community_rules"],
            Self::Hotkeys => &["hotkeys"],
            Self::Appearance => &["border", "transparency", "animation", "stackbar"],
            Self::Bar => &["bar"],
            Self::Wallpaper => &["wallpaper", "desktop_icons"],
            Self::Rgb => &["rgb"],
            Self::Daemon => &["daemon", "update"],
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

/// A group of settings of the General page: title, explanation and keys of `[general]`.
pub(crate) struct Group {
    pub title: &'static str,
    pub intro: Option<&'static str>,
    pub keys: &'static [&'static str],
}

/// The General page in groups. Keys of `[general]` that no group lists (newer settings) are shown
/// under "More options".
pub(crate) const GENERAL_GROUPS: [Group; 4] = [
    Group {
        title: "Focus and mouse",
        intro: None,
        keys: &["focus_follows_mouse", "mouse_follows_focus", "follow_activation", "workspace_back_and_forth"],
    },
    Group {
        title: "New windows",
        intro: Some("Where windows go that no rule places."),
        keys: &["new_window", "new_window_position", "new_window_monitor"],
    },
    Group { title: "Floating windows", intro: None, keys: &["float_non_resizable", "float_override"] },
    Group {
        title: "Moving, resizing and hiding",
        intro: None,
        keys: &["cross_monitor_move", "resize_delta", "window_hiding"],
    },
];

/// Keys of `[general]` edited on another page.
const GENERAL_ELSEWHERE: [&str; 1] = ["default_workspaces"];

pub(crate) fn general(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    widgets::page_title(ui, s::PAGE_GENERAL, Some("How Tessera focuses, places, floats and hides windows."));
    let general = KeyPath::parse("general");
    for group in &GENERAL_GROUPS {
        widgets::section_title(ui, group.title, group.intro);
        generic::fields(ui, ctx, &general, group.keys);
    }
    // Everything else, folded: rarely changed options and settings newer than this page.
    let mut skip: Vec<&str> = GENERAL_GROUPS.iter().flat_map(|g| g.keys.iter().copied()).collect();
    skip.extend(GENERAL_ELSEWHERE);
    let rest: Vec<KeyPath> = generic::section_keys(ctx, &general, &skip).into_iter().map(|k| general.key(k)).collect();
    // Folded, below a line (Scry's `details.advanced`; the arrow turns by 90°).
    ui.add_space(theme::GAP_M);
    ui.separator();
    let open = rest.iter().any(|p| ctx.highlight_inside(p)).then_some(true);
    widgets::more_options(ui, "general-more", s::MORE_OPTIONS, open, |ui| {
        widgets::hint(ui, "Rarely changed options.");
        generic::section(ui, ctx, &general, &skip);
    });
    ui.add_space(theme::GROUP_GAP);
    ui.horizontal(|ui| {
        widgets::hint(ui, "The default workspace names are edited on the");
        if ui.link(s::PAGE_MONITORS).clicked() {
            ctx.act(Action::Open(Page::Monitors, Some(general.key("default_workspaces"))));
        }
        widgets::hint(ui, "page.");
    });
}

pub(crate) fn layout(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    widgets::page_title(ui, s::PAGE_LAYOUT, Some("The default layout, the gaps between windows and the layout cycle."));
    generic::section(ui, ctx, &KeyPath::parse("layout"), &[]);
    let layouts = KeyPath::parse("layouts");
    widgets::section_title_at(
        ui,
        Some((ctx, &layouts)),
        "Custom layouts",
        Some(
            "Layouts of columns or rows, referenced as custom:<name> (columns as in komorebi). Add one by name below.",
        ),
    );
    generic::section(ui, ctx, &layouts, &[]);
    let scratchpad = KeyPath::parse("scratchpad");
    widgets::section_title_at(ui, Some((ctx, &scratchpad)), "Scratchpad", Some("Size of the scratchpad window."));
    generic::section(ui, ctx, &scratchpad, &[]);
}

/// The sections of the Borders & effects page: key, title and explanation.
pub(crate) const APPEARANCE_SECTIONS: [(&str, &str, &str); 4] = [
    ("border", "Borders", "Focus borders around windows (system colours on Windows 11 or an overlay)."),
    ("transparency", "Transparency", "Make unfocused windows translucent."),
    ("animation", "Animation", "Animate window movements."),
    ("stackbar", "Stackbar", "Tabs above stacked containers."),
];

pub(crate) fn appearance(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    widgets::page_title(ui, s::PAGE_APPEARANCE, None);
    for (section, title, intro) in APPEARANCE_SECTIONS {
        let path = KeyPath::root().key(section);
        widgets::section_title_at(ui, Some((ctx, &path)), title, Some(intro));
        generic::section(ui, ctx, &path, &[]);
    }
}

/// The Daemon page in groups: logs, the session, how Tessera tells you about itself, and the
/// programs it starts. Keys of `[daemon]` that no group lists are shown below.
pub(crate) const DAEMON_GROUPS: [Group; 4] = [
    Group { title: "Logs", intro: None, keys: &["log_level", "log_retention_days"] },
    Group { title: "Session", intro: None, keys: &["restore_session", "watch_config"] },
    Group { title: "Tray and notifications", intro: None, keys: &["tray_icon", "notify_errors"] },
    Group {
        title: "Companion programs",
        intro: Some(
            "Tessera starts these programs and restarts them when they stop. The bar runs only with [bar] \
             enabled, the wallpaper and RGB service only while the wallpaper or the RGB lighting is on.",
        ),
        keys: &["start_bar", "start_fx"],
    },
];

pub(crate) fn daemon(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    config_arg: Option<&std::path::Path>,
    autostart: &crate::autostart::Autostart,
) {
    widgets::page_title(
        ui,
        s::PAGE_DAEMON,
        Some("Process settings of tessera.exe: logging, session, tray, companions."),
    );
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
    super::startup::section(ui, ctx, autostart);
    let daemon = KeyPath::parse("daemon");
    for group in &DAEMON_GROUPS {
        widgets::section_title(ui, group.title, group.intro);
        generic::fields(ui, ctx, &daemon, group.keys);
    }
    // Settings newer than this page.
    let listed: Vec<&str> = DAEMON_GROUPS.iter().flat_map(|g| g.keys.iter().copied()).collect();
    if !generic::section_keys(ctx, &daemon, &listed).is_empty() {
        widgets::section_title(ui, s::MORE_OPTIONS, None);
        generic::section(ui, ctx, &daemon, &listed);
    }
    super::updates::section(ui, ctx);
    let layers = ctx.doc.layers();
    if layers.defaults_file.is_some() || layers.policy_file.is_some() || !layers.notes.is_empty() {
        widgets::section_title(ui, "Machine configuration", None);
        if let Some(p) = &layers.defaults_file {
            ui.label(format!("{} Machine defaults: {}", s::MACHINE, p.display()));
        }
        if let Some(p) = &layers.policy_file {
            ui.label(format!("{} Policy: {} ({} locked values)", s::LOCKED, p.display(), layers.locked.len()));
        }
        for n in &layers.notes {
            ui.label(RichText::new(n).color(widgets::warning()));
        }
    }
}

pub(crate) fn other(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    widgets::page_title(ui, s::PAGE_OTHER, Some("Settings without a dedicated page."));
    let sections = uncovered_sections(ctx);
    if sections.is_empty() {
        widgets::hint(ui, "Every setting has a dedicated page.");
    }
    generic::everything(ui, ctx, &sections);
}

pub(crate) fn all(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    widgets::page_title(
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

    /// B20: every key of `[daemon]` is in one group of the Daemon page.
    #[test]
    fn daemon_groups_cover_the_section() {
        let schema = crate::schema::Schema::new(crate::backend::config::schema_json());
        let Some(crate::schema::Kind::Object { fields, .. }) =
            schema.node_at(&KeyPath::parse("daemon"), None).map(|n| n.non_null().kind())
        else {
            panic!("[daemon] is a table");
        };
        let listed: Vec<&str> = DAEMON_GROUPS.iter().flat_map(|g| g.keys.iter().copied()).collect();
        for (name, _) in &fields {
            assert_eq!(listed.iter().filter(|k| *k == name).count(), 1, "daemon.{name}");
        }
        assert_eq!(listed.len(), fields.len(), "{listed:?}");
    }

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
        assert_eq!(Page::for_path(&KeyPath::parse("desktop_icons.opacity")), Page::Wallpaper);
        assert_eq!(Page::for_path(&KeyPath::parse("update.channel")), Page::Daemon);
        assert_eq!(Page::for_path(&KeyPath::parse("future_section.x")), Page::Other);
        assert_eq!(Page::for_path(&KeyPath::root()), Page::Advanced);
    }

    /// Pages render without changing the document, with unset values everywhere and with some
    /// set (review phase 6, attempt 12).
    #[test]
    fn pages_render_without_changes() {
        use crate::ui::test_support::{doc, render};
        use crate::ui::widgets::{Live, UiState};
        type PageFn = fn(&mut Ui, &mut Ctx<'_>);
        let pages: [(&str, PageFn); 8] = [
            ("general", general),
            ("layout", layout),
            ("appearance", appearance),
            ("bar", super::super::bar::page),
            ("wallpaper", super::super::fx::wallpaper),
            ("rgb", super::super::fx::rgb),
            ("hotkeys", super::super::hotkeys_page::page),
            ("desktop icons", super::super::desktop_icons::editor),
        ];
        let texts = [
            "",
            "[general]\nresize_delta = 30\n[bar]\nposition = \"bottom\"\n[hotkeys.modes.resize]\nenter = \"alt+r\"\n",
        ];
        for text in texts {
            for (name, page) in pages {
                let mut d = doc(text);
                let mut state = UiState::default();
                let _ = render(&mut d, &mut state, &Live::default(), page);
                assert!(!d.is_dirty(), "{name} with {text:?}");
            }
        }
    }
}
