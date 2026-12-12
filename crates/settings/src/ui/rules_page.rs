//! App rules: the user's rules as a list of apps (left) and the selected app (right): what
//! happens with its windows (quick-choice tiles), where they go, more options and its window
//! variants, each with a live check against the open windows. Separate rules of one app can be
//! combined into one. App groups (one rule for several apps) are listed above the apps; their
//! detail edits their apps and then the same settings. The community rules are a subpage, opened
//! by the tile below the list.

use eframe::egui::{self, RichText, Ui};
use tessera_config::community::{CommunityStatus, DEFAULT_URL, format_time, relative_time};
use toml::{Table, Value};

use crate::app_rules::{self, App, AppKey, Applies, Behaviour, BehaviourState};
use crate::choices::{self, Source};
use crate::community::{Exclusion, exclude_positions};
use crate::keypath::{KeyPath, Seg};
use crate::rules::{self, MatchOp, SimpleMatcher, VariantBy};
use crate::strings as s;
use crate::validation::Severity;
use crate::value;
use crate::worker::Job;

use super::generic;
use super::icons::{self, Symbol};
use super::kit;
use super::pages::{Page, Sub, SubDef};
use super::theme;
use super::widgets::{self, Action, Ctx, MenuItem, NoticeKind};

/// The id of the subpage of the community rules.
const COMMUNITY: &str = "community";
/// Its title (the tile, the breadcrumb, the search).
const COMMUNITY_TITLE: &str = "Community rules";

/// The subpages of the App rules page of which there is only one: the community rules. The rules
/// themselves stay on the page (a jump to one selects its app in the list).
pub(crate) const SUBPAGES: &[SubDef] = &[SubDef { id: COMMUNITY, title: COMMUNITY_TITLE, keys: &["community_rules"] }];

/// The subpage of the App rules page that shows `path`, for subpages of list elements: there are
/// none (`None`: the static subpages decide, see [`super::pages::Page::locate`]).
pub(crate) fn locate(path: &KeyPath, doc: &crate::document::Document) -> Option<Sub> {
    let _ = (path, doc);
    None
}

/// The title of a subpage of the App rules page that shows a list element: there are none
/// (`None`: the title of its [`SubDef`]).
pub(crate) fn sub_title(sub: &Sub, doc: &crate::document::Document) -> Option<String> {
    let _ = (sub, doc);
    None
}

/// The description of the page (its header).
const DESCRIPTION: &str = "Give applications a fixed place, or change how Tessera manages their windows.";
/// The description of the community rules (their subpage).
const COMMUNITY_DESCRIPTION: &str = "Community-maintained rules for applications with unusual windows. Tessera \
     downloads them regularly and applies them below your rules: your rules always win.";
/// How the built-in download address of the community rules is shown (the address itself names
/// the program the list comes from).
const COMMUNITY_LIST: &str = "the community list";
/// The switch of the community rules (their own label and help, without the schema's wording).
const COMMUNITY_ENABLED: (&str, &str) =
    ("Use the community rules", "Download them regularly and apply them below your own rules.");

/// The titles of the blocks of an app's detail.
const WHICH_WINDOWS: &str = "Which windows";
const WHAT_HAPPENS: &str = "What happens with its windows";
const WHAT_HAPPENS_VARIANT: &str = "What happens with these windows";
const WHERE_THEY_GO: &str = "Where they go";
const SIZE_AND_POSITION: &str = "Size and position";

/// The descriptions of the quick-choice tiles of the behaviour.
const fn behaviour_description(b: Behaviour) -> &'static str {
    match b {
        Behaviour::Auto => "Normal windows tile; dialogs and fixed-size windows float.",
        Behaviour::Tile => "The windows take their place in the layout.",
        Behaviour::Float => "The windows float, optionally at a fixed place and size.",
        Behaviour::Scratchpad => "Hidden until toggle-scratchpad shows them.",
        Behaviour::Ignore => "Tessera does not manage these windows at all.",
    }
}

/// Width of the app list.
const LIST_WIDTH: f32 = 260.0;
/// The list and the app are at least this high, even in a very low window.
const SPLIT_MIN_HEIGHT: f32 = 240.0;
/// Height of an entry of the app list.
const ROW_HEIGHT: f32 = 38.0;
/// Size of an app's icon.
const ICON: f32 = 22.0;

fn rules_path() -> KeyPath {
    KeyPath::parse("rules")
}

/// Whether the page shows the app list and an app (`sub` is the subpage shown): then the list
/// and the app scroll on their own and the page is not put into the scroll area of the other
/// pages. The community rules subpage scrolls like any page.
pub(crate) fn scrolls_itself(sub: Option<&Sub>) -> bool {
    sub.is_none_or(|s| s.id != COMMUNITY)
}

pub(crate) fn page(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    if let Some(sub) = ctx.state.sub.clone() {
        if sub.id == COMMUNITY {
            community_page(ui, ctx, &sub);
            return;
        }
        ctx.state.sub = None;
    }
    kit::page_header(ui, ctx, Page::Rules, DESCRIPTION);
    let own = ctx.doc.own_items(&rules_path());
    let apps = app_rules::apps(&own);
    follow_highlight(ctx, &apps);
    if ctx.state.rule_app.as_ref().is_none_or(|k| !apps.iter().any(|a| &a.key == k)) {
        ctx.state.rule_app = apps.first().map(|a| a.key.clone());
    }
    let windows: &[rules::OpenWindow] = if ctx.live.running() { &ctx.live.windows } else { &[] };
    let wanted = super::app_icons::requests(&own, &apps, windows);
    ctx.state.app_icons.update(ui.ctx(), &wanted);
    // The list and the app scroll on their own, each down to the bottom of the window (this
    // page is not inside the scroll area of the other pages, see [`scrolls_itself`]). Every app
    // keeps its own place, a newly chosen one starts at the top.
    let height = ui.available_height().max(SPLIT_MIN_HEIGHT);
    let split = ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(LIST_WIDTH);
            egui::ScrollArea::vertical().id_salt("rules-app-list").max_height(height).auto_shrink([true, false]).show(
                ui,
                |ui| {
                    app_list(ui, ctx, &own, &apps);
                    ui.add_space(theme::GROUP_GAP);
                    let summary = community_summary(ctx);
                    kit::open_tile(
                        ui,
                        ctx,
                        Page::Rules,
                        Sub::of(COMMUNITY),
                        kit::Icon::Rules,
                        COMMUNITY_TITLE,
                        &summary,
                    );
                    ui.add_space(theme::PAGE_END);
                },
            );
        });
        // A line between the list and the app, as high as the taller of both (a separator would
        // take the whole height of the page).
        ui.add_space(theme::GAP_L);
        let x = ui.cursor().left();
        ui.add_space(theme::GAP_L);
        ui.vertical(|ui| {
            // The app chosen in this frame's list (a click there changes it): read after the
            // list, so that it is never drawn in the scroll area of the app before (P6v17-N1).
            let shown_app = ctx.state.rule_app.clone();
            egui::ScrollArea::vertical()
                .id_salt(("rules-app-detail", shown_app))
                .max_height(height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    detail(ui, ctx, &own, &apps);
                    ui.add_space(theme::PAGE_END);
                });
        });
        x
    });
    let border = theme::of(theme::theme_of(ui.visuals())).border;
    ui.painter().vline(split.inner, split.response.rect.y_range(), egui::Stroke::new(1.0_f32, border));
}

/// A block of the editor of an app: a strong section title (a jump to `at` scrolls to it) and
/// the rows below it, on a card of their own; `nested` (inside a card already: a window variant,
/// one of several rules of an app) without the card.
fn block<R>(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    nested: bool,
    at: Option<&KeyPath>,
    title: &str,
    body: impl FnOnce(&mut Ui, &mut Ctx<'_>) -> R,
) -> R {
    match at {
        Some(p) => kit::section_title(ui, Some((&mut *ctx, p)), title, None),
        None => kit::section_title(ui, None, title, None),
    }
    if nested { body(ui, ctx) } else { kit::card(ui, |ui| body(ui, ctx)) }
}

/// A jump to a rule (search, problems list) selects the app that contains it.
fn follow_highlight(ctx: &mut Ctx<'_>, apps: &[App]) {
    let Some(h) = ctx.state.highlight.clone() else { return };
    if !h.starts_with(&rules_path()) {
        return;
    }
    if let Some(Seg::Index(i)) = h.segments().get(1)
        && let Some(app) = app_rules::app_of(apps, *i)
    {
        ctx.state.rule_app = Some(app.key.clone());
        ctx.state.rule_filter.clear();
    }
}

/// Stores a changed rule or variant as one undo step.
fn set_table(ctx: &mut Ctx<'_>, p: &KeyPath, t: Table) {
    ctx.doc.end_edit();
    ctx.set(p, Value::Table(t));
    ctx.doc.end_edit();
}

// ---------------------------------------------------------------------------------------------
// The app list
// ---------------------------------------------------------------------------------------------

fn app_list(ui: &mut Ui, ctx: &mut Ctx<'_>, own: &[Value], apps: &[App]) {
    let path = rules_path();
    let locked = ctx.locked(&path);
    let count = apps.iter().filter(|a| !a.other && !a.is_group()).count();
    kit::section_title(ui, Some((&mut *ctx, &path)), &format!("Apps ({count})"), None);
    widgets::status_icons(ui, ctx, &path);
    ui.add(widgets::field(&mut ctx.state.rule_filter).hint_text("Search apps…").desired_width(f32::INFINITY));
    ui.add_enabled_ui(!locked, |ui| {
        ui.horizontal(|ui| {
            let (symbol, text) = if ctx.state.rule_adding { (Symbol::X, "Close") } else { (Symbol::Plus, s::ADD_APP) };
            let resp = icons::button(ui, true, symbol, text, false)
                .on_hover_text("Add an app from an open window or by its executable");
            if resp.clicked() {
                ctx.state.rule_adding = !ctx.state.rule_adding;
            }
            new_group_menu(ui, ctx, apps);
        });
    });
    if ctx.state.rule_adding && !locked {
        add_picker(ui, ctx, apps);
    }
    ui.add_space(theme::GAP_S);
    let filter = ctx.state.rule_filter.clone();
    let shown: Vec<&App> = apps.iter().filter(|a| app_rules::app_matches(own, a, &filter)).collect();
    if apps.is_empty() {
        widgets::hint(ui, "No app rules yet. Add an app to give its windows a fixed place.");
    } else if shown.is_empty() {
        widgets::hint(ui, "No app matches the search.");
    }
    // Groups first, then the apps (with a heading only after groups), then the other rules.
    let groups_shown = shown.iter().any(|a| a.is_group());
    let mut section: Option<&str> = None;
    for app in shown {
        let this = if app.is_group() {
            s::GROUPS
        } else if app.other {
            "Other window rules"
        } else {
            "Apps"
        };
        if section != Some(this) && (this != "Apps" || groups_shown) {
            ui.add_space(theme::GAP_S);
            ui.label(RichText::new(this).size(theme::SMALL_SIZE).weak());
        }
        section = Some(this);
        let summary = app_rules::app_summary(own, app);
        let worst = app.rules.iter().filter_map(|i| ctx.doc.worst_under(&path.index(*i))).max();
        let icons = row_icons(ctx, own, app);
        let selected = ctx.state.rule_app.as_ref() == Some(&app.key);
        if app_row(ui, selected, &icons, &app.name, &summary, worst, app.other).clicked() {
            ctx.state.rule_app = Some(app.key.clone());
        }
    }
    widgets::appended_note(ui, ctx, &path, |v| v.as_table().map(rules::summary).unwrap_or_default());
}

/// The icons of an app in the list: its own, or for a group those of its first three apps
/// (a letter tile of the group's name without any).
fn row_icons(ctx: &Ctx<'_>, own: &[Value], app: &App) -> Vec<(Option<egui::TextureId>, String)> {
    if app.is_group() {
        let group = app.rules.first().and_then(|i| own.get(*i)).and_then(Value::as_table);
        let icons: Vec<(Option<egui::TextureId>, String)> = group
            .map(app_rules::members)
            .unwrap_or_default()
            .iter()
            .take(3)
            .map(|m| (ctx.state.app_icons.of_member(m).map(egui::TextureHandle::id), app_rules::member_name(m)))
            .collect();
        if !icons.is_empty() {
            return icons;
        }
    }
    vec![(ctx.state.app_icons.of_app(own, app).map(egui::TextureHandle::id), app.name.clone())]
}

/// The executables offered for a new group or a new app of a group: those of the open windows,
/// then those of the apps in the list, each once (ignoring case), without the apps `except`.
fn group_candidates(windows: &[rules::OpenWindow], apps: &[App], except: &[Value]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let open = windows.iter().map(|w| w.exe.as_str());
    let listed = apps.iter().filter(|a| !a.is_group()).filter_map(|a| a.exe.as_deref());
    for exe in open.chain(listed).map(str::trim).filter(|e| !e.is_empty()) {
        let taken = except.iter().filter_map(app_rules::member_exe).any(|m| m.trim().eq_ignore_ascii_case(exe));
        if !taken && !out.iter().any(|o| o.eq_ignore_ascii_case(exe)) {
            out.push(exe.to_owned());
        }
    }
    out
}

/// A menu of `exes` (and, with `empty`, an entry that adds an empty one); returns the one picked.
fn exe_menu(ui: &mut Ui, button: &str, hint: &str, exes: &[String], empty: Option<&str>) -> Option<String> {
    let (resp, inner) = icons::menu_button(ui, Symbol::Plus, Some(button), "", false, |ui| {
        ui.set_min_width(theme::MENU_MIN_WIDTH);
        let mut picked = None;
        if exes.is_empty() {
            ui.label(RichText::new("No open window or app to pick (refresh the window list).").weak());
        }
        egui::ScrollArea::vertical().id_salt((button, "exes")).max_height(280.0).show(ui, |ui| {
            for exe in exes {
                if ui.button(exe).clicked() {
                    picked = Some(exe.clone());
                    ui.close();
                }
            }
        });
        if let Some(text) = empty {
            ui.separator();
            if ui.button(text).clicked() {
                picked = Some(String::new());
                ui.close();
            }
        }
        picked
    });
    resp.on_hover_text(hint);
    inner.and_then(|i| i.inner)
}

/// "+ New group": the executables of the open windows and of the apps in the list; the one
/// picked starts `{ name = "New group", apps = ["<exe>"] }` at the end (one undo step).
fn new_group_menu(ui: &mut Ui, ctx: &mut Ctx<'_>, apps: &[App]) {
    let exes = group_candidates(&ctx.live.windows, apps, &[]);
    let hint = "Start an app group: several apps that share one rule";
    if let Some(exe) = exe_menu(ui, s::NEW_GROUP, hint, &exes, None) {
        start_group(ctx, &exe);
    }
}

/// Adds the group `{ name = "New group", apps = ["<exe>"] }` at the end and selects it.
fn start_group(ctx: &mut Ctx<'_>, exe: &str) {
    let len = ctx.doc.own_items(&rules_path()).len();
    let mut t = Table::new();
    t.insert("name".into(), Value::String(s::NEW_GROUP_NAME.into()));
    t.insert(app_rules::APPS.into(), Value::Array(vec![Value::String(exe.to_owned())]));
    ctx.doc.end_edit();
    ctx.insert(&rules_path(), len, Value::Table(t));
    ctx.doc.end_edit();
    ctx.state.rule_app = Some(AppKey::Group(len));
    ctx.act(Action::Notice(
        NoticeKind::Success,
        format!("New group with {exe}: add more apps and choose what happens with their windows."),
    ));
}

/// "Add app": an executable typed in, or the application of an open window.
fn add_picker(ui: &mut Ui, ctx: &mut Ctx<'_>, apps: &[App]) {
    let live = ctx.live;
    let mut add: Option<Table> = None;
    widgets::card(ui, |ui| {
        ui.horizontal(|ui| {
            let resp = ui.add(widgets::field(&mut ctx.state.rule_new_exe).hint_text("app.exe").desired_width(140.0));
            let exe = ctx.state.rule_new_exe.trim().to_owned();
            let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let clicked = ui.add_enabled(!exe.is_empty(), egui::Button::new("Add")).clicked();
            if (clicked || enter) && !exe.is_empty() {
                let mut t = Table::new();
                t.insert("exe".into(), Value::String(exe));
                add = Some(t);
            }
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new("or an open window:").size(theme::SMALL_SIZE).weak());
            if icons::icon_button(
                ui,
                true,
                Symbol::RefreshCw,
                "Ask Tessera for the open windows",
                icons::SIZE_SMALL,
                true,
            )
            .clicked()
            {
                ctx.act(Action::Job(Job::FetchState));
            }
            if live.snapshot_pending {
                ui.spinner();
            }
        });
        if live.windows.is_empty() {
            widgets::hint(ui, live.snapshot_error.as_deref().unwrap_or(s::NEEDS_DAEMON));
            return;
        }
        egui::ScrollArea::vertical().id_salt("add-app-windows").max_height(180.0).show(ui, |ui| {
            let mut seen: Vec<String> = Vec::new();
            for w in &live.windows {
                let key = if w.exe.is_empty() { format!("class:{}", w.class) } else { w.exe.to_lowercase() };
                if seen.contains(&key) {
                    continue;
                }
                seen.push(key);
                let label = if w.exe.is_empty() { &w.class } else { &w.exe };
                if ui.selectable_label(false, label).on_hover_text(&w.title).clicked() {
                    add = Some(rules::rule_for_window(w));
                }
            }
        });
    });
    if let Some(t) = add {
        add_app(ctx, apps, t);
    }
}

/// Adds the entry `t` at the end and selects it (an app that has rules already is selected
/// instead).
fn add_app(ctx: &mut Ctx<'_>, apps: &[App], t: Table) {
    ctx.state.rule_adding = false;
    ctx.state.rule_new_exe.clear();
    if let Some(exe) = app_rules::simple_exe(&t) {
        let key = AppKey::Exe(exe.to_lowercase());
        if apps.iter().any(|a| a.key == key) {
            ctx.act(Action::Notice(NoticeKind::Info, format!("{exe} has rules already; it is selected.")));
            ctx.state.rule_app = Some(key);
            return;
        }
    }
    let len = ctx.doc.own_items(&rules_path()).len();
    let key = app_rules::simple_exe(&t).map_or(AppKey::Rule(len), |e| AppKey::Exe(e.to_lowercase()));
    let what = rules::conditions_text(&t);
    ctx.insert(&rules_path(), len, Value::Table(t));
    ctx.state.rule_app = Some(key);
    ctx.act(Action::Notice(NoticeKind::Success, format!("{what} added: choose what happens with its windows.")));
}

/// The icon of an app in `rect`: the executable's icon, else a letter tile (monochrome: the
/// strong line colour with the letter in the text colour; an "other window rule" fainter).
fn paint_icon(ui: &Ui, rect: egui::Rect, icon: Option<egui::TextureId>, name: &str, other: bool) {
    let p = theme::of(theme::theme_of(ui.visuals()));
    let painter = ui.painter();
    if let Some(id) = icon {
        let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        painter.image(id, rect, uv, egui::Color32::WHITE);
        return;
    }
    let (fill, fg) = if other { (p.border, p.weak) } else { (p.border_strong, p.text) };
    painter.rect_filled(rect, egui::CornerRadius::same(5), fill);
    let letter = name.chars().find(|c| c.is_alphanumeric()).and_then(|c| c.to_uppercase().next()).unwrap_or('?');
    painter.text(rect.center(), egui::Align2::CENTER_CENTER, letter, egui::FontId::proportional(13.0), fg);
}

fn app_icon(ui: &mut Ui, icon: Option<egui::TextureId>, name: &str, other: bool) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ICON, ICON), egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        paint_icon(ui, rect, icon, name, other);
    }
}

/// The icons `icons` in `rect`: one icon, or up to three stacked (the first on top), each on the
/// page background.
fn paint_icons(ui: &Ui, rect: egui::Rect, icons: &[(Option<egui::TextureId>, String)], other: bool) {
    let shown = &icons[..icons.len().min(3)];
    let (step, size) = match shown.len() {
        0 => return,
        1 => {
            paint_icon(ui, rect, shown[0].0, &shown[0].1, other);
            return;
        }
        2 => (5.0, ICON - 5.0),
        _ => (4.0, ICON - 8.0),
    };
    let bg = theme::of(theme::theme_of(ui.visuals())).bg;
    let mut offset = step * if shown.len() == 2 { 1.0 } else { 2.0 };
    for (icon, name) in shown.iter().rev() {
        let r = egui::Rect::from_min_size(rect.min + egui::vec2(offset, offset), egui::vec2(size, size));
        ui.painter().rect_filled(r.expand(1.0), egui::CornerRadius::same(6), bg);
        paint_icon(ui, r, *icon, name, false);
        offset -= step;
    }
}

fn stacked_icon(ui: &mut Ui, icons: &[(Option<egui::TextureId>, String)]) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ICON, ICON), egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        paint_icons(ui, rect, icons, false);
    }
}

/// An entry of the app list: icon (stacked icons for a group), name, summary line and the sign of
/// its worst problem; the selected one on the selected fill with a light outline (like a chosen
/// tile).
fn app_row(
    ui: &mut Ui,
    selected: bool,
    icons: &[(Option<egui::TextureId>, String)],
    name: &str,
    summary: &str,
    worst: Option<Severity>,
    other: bool,
) -> egui::Response {
    let size = egui::vec2(ui.available_width(), ROW_HEIGHT);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
    let enabled = ui.is_enabled();
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, enabled, selected, name));
    if ui.is_rect_visible(rect) {
        let p = theme::of(theme::theme_of(ui.visuals()));
        if selected {
            let edge = egui::Stroke::new(theme::SELECTED_WIDTH, p.accent_fg);
            ui.painter().rect(rect, theme::RADIUS, p.selected, edge, egui::StrokeKind::Inside);
        } else if resp.hovered() && enabled {
            ui.painter().rect_filled(rect, theme::RADIUS, p.surface_hover);
        }
        let center = egui::pos2(rect.left() + theme::NAV_PADDING + ICON / 2.0, rect.center().y);
        let icon_rect = egui::Rect::from_center_size(center, egui::vec2(ICON, ICON));
        paint_icons(ui, icon_rect, icons, other);
        let left = icon_rect.right() + theme::GAP_L;
        let mut right = rect.right() - theme::NAV_PADDING;
        if let Some(severity) = worst {
            let size = egui::Vec2::splat(icons::SIZE_SMALL);
            let sign = egui::Rect::from_min_size(egui::pos2(right - size.x, rect.center().y - size.y / 2.0), size);
            icons::paint(ui.painter(), sign, icons::severity_symbol(severity), widgets::severity_color(severity));
            right -= 18.0;
        }
        let clip = egui::Rect::from_min_max(egui::pos2(left, rect.top()), egui::pos2(right, rect.bottom()));
        let painter = ui.painter().with_clip_rect(clip.intersect(ui.clip_rect()));
        let body = egui::TextStyle::Body.resolve(ui.style());
        painter.text(egui::pos2(left, rect.center().y), egui::Align2::LEFT_BOTTOM, name, body, p.text);
        let small = egui::FontId::proportional(theme::SMALL_SIZE);
        painter.text(egui::pos2(left, rect.center().y + 1.0), egui::Align2::LEFT_TOP, summary, small, p.weak);
        if resp.has_focus() {
            let stroke = egui::Stroke::new(theme::FOCUS_WIDTH, p.accent_fg);
            ui.painter().rect_stroke(rect, theme::RADIUS, stroke, egui::StrokeKind::Inside);
        }
    }
    resp
}

// ---------------------------------------------------------------------------------------------
// The selected app
// ---------------------------------------------------------------------------------------------

fn detail(ui: &mut Ui, ctx: &mut Ctx<'_>, own: &[Value], apps: &[App]) {
    let Some(app) = ctx.state.rule_app.as_ref().and_then(|k| apps.iter().find(|a| &a.key == k)).cloned() else {
        widgets::hint(ui, "Select an app on the left, or add one.");
        return;
    };
    let locked = ctx.locked(&rules_path());
    let icon = ctx.state.app_icons.of_app(own, &app).map(egui::TextureHandle::id);
    ui.add_enabled_ui(!locked, |ui| match (&app.key, app.rules.as_slice()) {
        (AppKey::Group(_), [i]) => group_entry_detail(ui, ctx, own, &app, *i),
        (_, [i]) => single_detail(ui, ctx, own, apps, &app, *i, icon),
        _ => several_detail(ui, ctx, own, apps, &app, icon),
    });
}

/// An app of one entry: header (icon, name, "⋯"), the groups it is in, "Make a group", then its
/// editor.
fn single_detail(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    own: &[Value],
    apps: &[App],
    app: &App,
    i: usize,
    icon: Option<egui::TextureId>,
) {
    let p = rules_path().index(i);
    let Some(t) = own.get(i).and_then(Value::as_table).cloned() else { return };
    let mut action = None;
    ui.horizontal(|ui| {
        app_icon(ui, icon, &app.name, app.other);
        let placeholder = app.exe.as_deref().map_or("Name", app_rules::exe_stem);
        let resp = name_field(ui, ctx, &p, &t, placeholder);
        ctx.take_highlight(&p, &resp);
        if let Some(exe) = &app.exe {
            ui.label(RichText::new(exe).color(theme::palette().weak));
        }
        widgets::problem_icon(ui, ctx, &p);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            action = app_menu(ui, &rule_items(i, own.len(), "Remove app"), &group_choices(own, apps, app));
            ui.label(
                RichText::new(format!("rule {} of {} in the file", i + 1, own.len())).size(theme::SMALL_SIZE).weak(),
            );
        });
    });
    if apply_app_action(ctx, own, apps, app, i, action) {
        return;
    }
    membership_lines(ui, ctx, own, apps, app);
    make_group_offer(ui, ctx, own, apps, i);
    entry_editor(ui, ctx, &p, &t, false);
}

/// The groups for the "⋯" menu of `app`: each group's entry, name and whether the app is in it.
fn group_choices(own: &[Value], apps: &[App], app: &App) -> Vec<(usize, String, bool)> {
    let member = app_rules::groups_of(own, app);
    apps.iter()
        .filter_map(|a| match a.key {
            AppKey::Group(g) => Some((g, a.name.clone(), member.contains(&g))),
            _ => None,
        })
        .collect()
}

/// An action of the "⋯" menu of an app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AppAction {
    Rule(RuleAction),
    AddToGroup(usize),
    RemoveFromGroup(usize),
}

/// The "more" menu (three dots) of an app: the actions of its entry (`items`), "Add to group…" (a submenu of
/// the groups) and "Remove from group <name>" for each group it is in (`groups`: entry, name,
/// whether it is in it).
fn app_menu(ui: &mut Ui, items: &[MenuItem<RuleAction>], groups: &[(usize, String, bool)]) -> Option<AppAction> {
    let (_, inner) = icons::menu_button(ui, Symbol::Ellipsis, None, s::ROW_MENU_HINT, true, |ui| {
        ui.set_min_width(theme::MENU_MIN_WIDTH);
        let mut chosen = None;
        let (remove, rest) = items.split_last().map_or((None, items), |(last, rest)| (Some(last), rest));
        for item in rest {
            menu_item(ui, item, &mut chosen);
        }
        if !items.is_empty() {
            ui.separator();
        }
        if groups.is_empty() {
            let resp = ui.add_enabled(false, egui::Button::new(s::ADD_TO_GROUP));
            resp.on_disabled_hover_text("There are no groups yet: start one with \"New group\".");
        } else {
            ui.menu_button(s::ADD_TO_GROUP, |ui| {
                for (g, name, member) in groups {
                    let resp = ui.add_enabled(!member, egui::Button::new(name));
                    let resp = resp
                        .on_hover_text("Add the app to this group; its own rule still wins over the group")
                        .on_disabled_hover_text("It is in this group already.");
                    if resp.clicked() {
                        chosen = Some(AppAction::AddToGroup(*g));
                        ui.close();
                    }
                }
            });
        }
        for (g, name, _) in groups.iter().filter(|g| g.2) {
            if ui.button(format!("Remove from group {name}")).clicked() {
                chosen = Some(AppAction::RemoveFromGroup(*g));
                ui.close();
            }
        }
        if let Some(item) = remove {
            menu_item(ui, item, &mut chosen);
        }
        chosen
    });
    inner.and_then(|i| i.inner)
}

/// One entry of [`app_menu`] (as `widgets::menu` draws it).
fn menu_item(ui: &mut Ui, item: &MenuItem<RuleAction>, chosen: &mut Option<AppAction>) {
    if item.separator {
        ui.separator();
    }
    let resp = ui.add_enabled(item.disabled.is_none(), egui::Button::new(&item.label));
    let resp = match (&item.disabled, &item.hint) {
        (Some(reason), _) => resp.on_disabled_hover_text(reason),
        (None, Some(hint)) => resp.on_hover_text(hint),
        (None, None) => resp,
    };
    if resp.clicked() {
        *chosen = Some(AppAction::Rule(item.action));
        ui.close();
    }
}

/// Applies an action of [`app_menu`] of `app` (whose entry is `i`, if it has one); returns
/// whether the entries changed.
fn apply_app_action(
    ctx: &mut Ctx<'_>,
    own: &[Value],
    apps: &[App],
    app: &App,
    i: usize,
    action: Option<AppAction>,
) -> bool {
    match action {
        None => false,
        Some(AppAction::Rule(a)) => apply_rule_action(ctx, own, i, Some(a)),
        Some(AppAction::AddToGroup(g)) => {
            add_to_group(ctx, own, apps, app, g);
            true
        }
        Some(AppAction::RemoveFromGroup(g)) => {
            remove_from_group(ctx, own, apps, app, g);
            true
        }
    }
}

fn group_name(apps: &[App], g: usize) -> String {
    apps.iter().find(|a| a.key == AppKey::Group(g)).map_or_else(|| format!("rule {}", g + 1), |a| a.name.clone())
}

/// Appends the conditions of `app` to the apps of the group `g`.
fn add_to_group(ctx: &mut Ctx<'_>, own: &[Value], apps: &[App], app: &App, g: usize) {
    let Some(member) = app_rules::app_member(own, app) else {
        ctx.act(Action::Notice(NoticeKind::Info, format!("{} has no condition to add to a group.", app.name)));
        return;
    };
    let len = own.get(g).and_then(Value::as_table).map_or(0, |t| app_rules::members(t).len());
    // P15v6-N1: not beyond the limit of alternatives (the file could not be saved then).
    if let Some(mut grown) = own.get(g).and_then(Value::as_table).cloned() {
        let mut list = app_rules::members(&grown).to_vec();
        list.push(member.clone());
        grown.insert(app_rules::APPS.into(), Value::Array(list));
        if let Err(e) = app_rules::within_alternatives(&grown) {
            ctx.act(Action::Notice(NoticeKind::Warning, e));
            return;
        }
    }
    ctx.doc.end_edit();
    ctx.insert(&rules_path().index(g).key(app_rules::APPS), len, member);
    ctx.doc.end_edit();
    let group = group_name(apps, g);
    ctx.act(Action::Notice(
        NoticeKind::Success,
        format!("{} is in the group {group} now; its own rule still wins over the group.", app.name),
    ));
}

/// Removes `app` from the apps of the group `g` (one undo step).
fn remove_from_group(ctx: &mut Ctx<'_>, own: &[Value], apps: &[App], app: &App, g: usize) {
    let Some(t) = own.get(g).and_then(Value::as_table) else { return };
    let kept: Vec<Value> =
        app_rules::members(t).iter().filter(|m| !app_rules::is_member(own, app, m)).cloned().collect();
    ctx.doc.end_edit();
    ctx.set(&rules_path().index(g).key(app_rules::APPS), Value::Array(kept));
    ctx.doc.end_edit();
    let group = group_name(apps, g);
    ctx.act(Action::Notice(NoticeKind::Success, format!("{} is no longer in the group {group}.", app.name)));
}

/// "Also in group Chat — its own rule wins", with a button that selects the group.
fn membership_lines(ui: &mut Ui, ctx: &mut Ctx<'_>, own: &[Value], apps: &[App], app: &App) {
    let groups = app_rules::groups_of(own, app);
    if groups.is_empty() {
        return;
    }
    block(ui, ctx, false, None, s::GROUPS, |ui, ctx| {
        for g in groups {
            ui.horizontal(|ui| {
                ui.label(format!("Also in group {} — its own rule wins", group_name(apps, g)));
                if ui.small_button(s::SHOW_GROUP).on_hover_text("Select the group").clicked() {
                    ctx.state.rule_app = Some(AppKey::Group(g));
                }
            });
        }
    });
}

/// "Apps with the same settings: X, Y — Make a group" for the entry `i` (or why it cannot).
fn make_group_offer(ui: &mut Ui, ctx: &mut Ctx<'_>, own: &[Value], apps: &[App], i: usize) {
    let peers = app_rules::same_settings(own, i);
    if peers.is_empty() {
        return;
    }
    let names: Vec<String> = peers
        .iter()
        .map(|j| app_rules::app_of(apps, *j).map_or_else(|| format!("rule {}", j + 1), |a| a.name.clone()))
        .collect();
    let mut chosen = vec![i];
    chosen.extend(&peers);
    let result = app_rules::make_group(own, &chosen);
    block(ui, ctx, false, None, s::MAKE_GROUP, |ui, ctx| {
        ui.label(format!("Apps with the same settings: {}", names.join(", ")));
        widgets::help_line(ui, "As a group they share one rule: one place to change what happens with their windows.");
        let button = ui.add_enabled(result.is_ok(), egui::Button::new(s::MAKE_GROUP));
        let button = match &result {
            Ok(_) => button.on_hover_text("Replace these rules by one group (Undo brings them back)"),
            Err(e) => button.on_disabled_hover_text(e.as_str()),
        };
        if let Err(e) = &result {
            ui.label(RichText::new(e).size(theme::SMALL_SIZE).color(widgets::warning()));
        }
        if button.clicked()
            && let Ok(group) = &result
        {
            make_group_now(ctx, own, &chosen, group.clone());
        }
    });
}

/// Replaces the entries `chosen` by the group `group` at the place of the first (one undo step).
fn make_group_now(ctx: &mut Ctx<'_>, own: &[Value], chosen: &[usize], group: Table) {
    let first = chosen.iter().copied().min().unwrap_or(0);
    let name = group.get("name").and_then(Value::as_str).unwrap_or("Group").to_owned();
    let new = app_rules::combined_rules(own, chosen, group);
    ctx.doc.end_edit();
    ctx.set(&rules_path(), Value::Array(new));
    ctx.doc.end_edit();
    ctx.state.rule_app = Some(AppKey::Group(first));
    ctx.act(Action::Notice(
        NoticeKind::Success,
        format!("The {} apps are the group {name} now. Undo brings their rules back.", chosen.len()),
    ));
}

/// An app group: header (stacked icons, name, "⋯"), its apps, the live check, then the same
/// settings and window variants as an app.
fn group_entry_detail(ui: &mut Ui, ctx: &mut Ctx<'_>, own: &[Value], app: &App, i: usize) {
    let p = rules_path().index(i);
    let Some(t) = own.get(i).and_then(Value::as_table).cloned() else { return };
    let icons = row_icons(ctx, own, app);
    let mut action = None;
    ui.horizontal(|ui| {
        stacked_icon(ui, &icons);
        let resp = name_field(ui, ctx, &p, &t, &app.name);
        ctx.take_highlight(&p, &resp);
        let n = app_rules::members(&t).len();
        let count = if n == 1 { "1 app".to_owned() } else { format!("{n} apps") };
        ui.label(RichText::new(count).color(theme::palette().weak));
        widgets::problem_icon(ui, ctx, &p);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            action = widgets::menu(ui, &rule_items(i, own.len(), "Remove group"));
            ui.label(
                RichText::new(format!("rule {} of {} in the file", i + 1, own.len())).size(theme::SMALL_SIZE).weak(),
            );
        });
    });
    if apply_rule_action(ctx, own, i, action) {
        return;
    }
    widgets::help_line(
        ui,
        "The settings below apply to the windows of every app of the group. An app's own rule wins over its group.",
    );
    let ap = p.key(app_rules::APPS);
    let title = format!("Apps ({})", app_rules::members(&t).len());
    block(ui, ctx, false, Some(&ap), &title, |ui, ctx| {
        members_section(ui, ctx, &p, &t, own);
        live_line(ui, ctx, rules::matching_windows(&t, &ctx.live.windows));
    });
    settings_editor(ui, ctx, &p, &t, None, &[], false);
    variants_section(ui, ctx, &p, &t);
}

/// The apps of a group: one row each (icon, executable, ⋯) with its extra conditions under a
/// fold, an error without any, and "+ Add app".
fn members_section(ui: &mut Ui, ctx: &mut Ctx<'_>, p: &KeyPath, t: &Table, own: &[Value]) {
    let ap = p.key(app_rules::APPS);
    let list = app_rules::members(t).to_vec();
    widgets::problem_icon(ui, ctx, &ap);
    if list.is_empty() {
        ui.label(RichText::new("A group needs at least one app: add one below.").color(widgets::error()));
    }
    let len = list.len();
    let mut op = None;
    for (k, m) in list.iter().enumerate() {
        let mp = ap.index(k);
        ui.horizontal(|ui| {
            let icon = ctx.state.app_icons.of_member(m).map(egui::TextureHandle::id);
            app_icon(ui, icon, &app_rules::member_name(m), false);
            member_exe_editor(ui, ctx, &mp, m);
            widgets::problem_icon(ui, ctx, &mp);
            if let Some(o) = widgets::menu(ui, &widgets::element_items(k, len, "Remove from the group")) {
                op = Some((k, o));
            }
        });
        ui.indent((&mp, "member"), |ui| member_conditions(ui, ctx, &mp, m));
        // A table that is only an executable as text again is written as a plain string.
        if let Some(Value::Table(after)) = ctx.value(&mp)
            && Value::Table(after.clone()) != *m
            && app_rules::member_value(after.clone()).is_str()
        {
            ctx.set(&mp, app_rules::member_value(after));
        }
    }
    if let Some((k, o)) = op {
        widgets::apply_element_op(ctx, &ap, k, o);
    }
    let apps = app_rules::apps(own);
    let exes = group_candidates(&ctx.live.windows, &apps, &list);
    let hint = "Add an app from an open window or the list, or by its executable";
    if let Some(exe) = exe_menu(ui, s::ADD_APP, hint, &exes, Some("Empty (type its executable)")) {
        ctx.insert(&ap, len, Value::String(exe));
    }
}

/// The executable of an app of a group: a text field for a plain string (it stays one), the
/// condition editor (operator, not, case) for a table.
fn member_exe_editor(ui: &mut Ui, ctx: &mut Ctx<'_>, mp: &KeyPath, m: &Value) {
    match m {
        Value::String(exe) => {
            let mut text = exe.clone();
            let resp = ui.add(widgets::field(&mut text).hint_text("app.exe").desired_width(200.0));
            if resp.changed() {
                ctx.set(mp, Value::String(text));
            }
            if resp.lost_focus() {
                ctx.doc.end_edit();
            }
            ctx.take_highlight(mp, &resp);
            let found = choices::choices(Source::OpenExes, mp, &ctx.known());
            if let Some(Value::String(picked)) = widgets::suggestions(ui, (mp, "open"), &found) {
                ctx.doc.end_edit();
                ctx.set(mp, Value::String(picked));
                ctx.doc.end_edit();
            }
        }
        Value::Table(t) => {
            let ep = mp.key("exe");
            matcher_editor(ui, ctx, &ep, t.get("exe"));
        }
        other => widgets::edit_inline_toml(ui, ctx, mp, Some(other)),
    }
}

/// The extra conditions of an app of a group under a fold: class, title and path with `match`
/// for a table; for a plain executable the buttons that add one (they make it a table).
fn member_conditions(ui: &mut Ui, ctx: &mut Ctx<'_>, mp: &KeyPath, m: &Value) {
    let set = match m {
        Value::Table(t) => ["class", "title", "path"].iter().filter(|k| t.contains_key(**k)).count(),
        _ => 0,
    };
    let title = if set == 0 { "Conditions".to_owned() } else { format!("Conditions ({set} set)") };
    let open = ["class", "title", "path", "match"].iter().any(|k| ctx.highlight_inside(&mp.key(*k))).then_some(true);
    widgets::accordion(ui, title, (mp, "conditions")).default_open(false).open(open).show(ui, |ui| match m {
        Value::Table(t) => {
            let any = t.get("match").and_then(Value::as_str) == Some("any");
            widgets::help_line(
                ui,
                if any {
                    "One of them must match, in addition to the executable."
                } else {
                    "All of them must match, in addition to the executable."
                },
            );
            conditions_grid(ui, ctx, mp, &["class", "title", "path"], None);
            conditions_match_choice(ui, ctx, mp, t, "of this app");
        }
        _ => {
            widgets::help_line(
                ui,
                "Only the executable is compared (ignoring case). A condition on the window class, title or path \
                 narrows the app down.",
            );
            let mut add = None;
            ui.horizontal(|ui| {
                for (key, label) in [("class", "Window class"), ("title", "Title"), ("path", "Executable path")] {
                    if icons::button(ui, true, Symbol::Plus, label, true).clicked() {
                        add = Some(key);
                    }
                }
            });
            if let Some(key) = add {
                let mut t = app_rules::member_table(m);
                t.insert(key.into(), Value::String(String::new()));
                ctx.doc.end_edit();
                ctx.set(mp, Value::Table(t));
                ctx.doc.end_edit();
            }
        }
    });
}

/// The name of an entry (removed when emptied).
fn name_field(ui: &mut Ui, ctx: &mut Ctx<'_>, p: &KeyPath, t: &Table, placeholder: &str) -> egui::Response {
    let np = p.key("name");
    let mut text = t.get("name").and_then(Value::as_str).unwrap_or_default().to_owned();
    let resp = ui.add(widgets::field(&mut text).hint_text(placeholder).desired_width(200.0)).on_hover_text("Name");
    if resp.changed() {
        if text.trim().is_empty() {
            ctx.reset(&np);
        } else {
            ctx.set(&np, Value::String(text));
        }
    }
    if resp.lost_focus() {
        ctx.doc.end_edit();
    }
    ctx.take_highlight(&np, &resp);
    resp
}

/// Applies a "⋯" action to the entry `i`; returns whether one was applied.
fn apply_rule_action(ctx: &mut Ctx<'_>, own: &[Value], i: usize, action: Option<RuleAction>) -> bool {
    match action {
        Some(RuleAction::Element(op)) => widgets::apply_element_op(ctx, &rules_path(), i, op),
        Some(RuleAction::Duplicate) => {
            if let Some(v) = own.get(i) {
                ctx.insert(&rules_path(), i + 1, v.clone());
            }
        }
        None => return false,
    }
    true
}

/// An app of several entries: the groups it is in, "Combine into one app", then each entry on a
/// card.
fn several_detail(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    own: &[Value],
    apps: &[App],
    app: &App,
    icon: Option<egui::TextureId>,
) {
    let mut action = None;
    ui.horizontal(|ui| {
        app_icon(ui, icon, &app.name, app.other);
        ui.label(RichText::new(&app.name).strong().size(widgets::SECTION_SIZE));
        if let Some(exe) = &app.exe {
            ui.label(RichText::new(exe).weak());
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            action = app_menu(ui, &[], &group_choices(own, apps, app));
        });
    });
    if apply_app_action(ctx, own, apps, app, app.rules.first().copied().unwrap_or(0), action) {
        return;
    }
    membership_lines(ui, ctx, own, apps, app);
    combine_banner(ui, ctx, own, app);
    let len = own.len();
    for &i in &app.rules {
        let p = rules_path().index(i);
        let Some(t) = own.get(i).and_then(Value::as_table).cloned() else { continue };
        let title = RichText::new(format!("Rule {}: {}", i + 1, rules::summary(&t)));
        let title = widgets::marked(title, ctx.doc.worst_under(&p));
        let action = generic::collapsing_with_menu(
            ui,
            ctx,
            &p,
            title,
            false,
            |ui, _| widgets::menu(ui, &rule_items(i, len, "Remove rule")),
            |ui, ctx| entry_editor(ui, ctx, &p, &t, true),
        );
        if apply_rule_action(ctx, own, i, action) {
            break;
        }
    }
}

/// [`app_rules::combine`] for the rules as they are, remembered between frames: it tries every
/// combination of the variants (up to 1 024), which need not happen 60 times a second.
fn combine_cached(own: &[Value], members: &[usize]) -> Result<app_rules::Combined, String> {
    type Cached = (Vec<Value>, Vec<usize>, Result<app_rules::Combined, String>);
    thread_local! {
        static LAST: std::cell::RefCell<Option<Cached>> = const { std::cell::RefCell::new(None) };
    }
    LAST.with(|last| {
        let mut last = last.borrow_mut();
        if let Some((rules, m, result)) = last.as_ref()
            && rules.as_slice() == own
            && m.as_slice() == members
        {
            return result.clone();
        }
        let result = app_rules::combine(own, members);
        *last = Some((own.to_vec(), members.to_vec(), result.clone()));
        result
    })
}

/// "N separate rules" with the button that combines them (or why it cannot).
fn combine_banner(ui: &mut Ui, ctx: &mut Ctx<'_>, own: &[Value], app: &App) {
    let result = combine_cached(own, &app.rules);
    block(ui, ctx, false, None, "Separate rules", |ui, ctx| {
        ui.label(format!("{} has {} separate rules.", app.name, app.rules.len()));
        widgets::help_line(
            ui,
            "Combined into one app, the rules without a class or title condition become its settings and the \
             others its window variants.",
        );
        let button = ui.add_enabled(result.is_ok(), egui::Button::new("Combine into one app"));
        let button = match &result {
            Ok(_) => button.on_hover_text("Replace these rules by one entry (Undo brings them back)"),
            Err(e) => button.on_disabled_hover_text(e.as_str()),
        };
        if let Err(e) = &result {
            ui.label(RichText::new(e).size(theme::SMALL_SIZE).color(widgets::warning()));
        }
        if button.clicked()
            && let Ok(c) = &result
        {
            combine_now(ctx, own, app, c.clone());
        }
    });
}

/// Replaces the entries of `app` by their combined entry (one undo step).
fn combine_now(ctx: &mut Ctx<'_>, own: &[Value], app: &App, combined: app_rules::Combined) {
    let (defaults, variants) = (combined.defaults, combined.variants);
    let new = app_rules::combined_rules(own, &app.rules, combined.table);
    ctx.doc.end_edit();
    ctx.set(&rules_path(), Value::Array(new));
    ctx.doc.end_edit();
    let n = app.rules.len();
    let variants = if variants == 1 { "1 window variant".to_owned() } else { format!("{variants} window variants") };
    ctx.act(Action::Notice(
        NoticeKind::Success,
        format!(
            "The {n} rules of {} are one app now: {defaults} gave its settings, {variants}. Undo brings them back.",
            app.name
        ),
    ));
}

/// The editor of one entry: its conditions, the live check, its settings and its variants
/// (`in_group`: one of several entries of an app, on a card of its own already).
fn entry_editor(ui: &mut Ui, ctx: &mut Ctx<'_>, p: &KeyPath, t: &Table, in_group: bool) {
    let other = !t.contains_key("exe") && !t.contains_key("path");
    let header: &[&str] = match (other, t.contains_key("exe")) {
        (true, _) => &["class", "title", "exe", "path"],
        (false, true) => &["exe"],
        (false, false) => &["path"],
    };
    let more: Vec<&str> = if other {
        Vec::new()
    } else {
        ["class", "title", "path", "exe"].into_iter().filter(|k| !header.contains(k)).collect()
    };
    block(ui, ctx, in_group, None, WHICH_WINDOWS, |ui, ctx| {
        if in_group {
            generic::fields(ui, ctx, p, &["name"]);
        }
        let need = if header.len() > 1 { s::REQUIRED_ONE_OF_HINT } else { s::REQUIRED_HINT };
        conditions_grid(ui, ctx, p, header, Some(need));
        live_line(ui, ctx, rules::matching_windows(t, &ctx.live.windows));
        let uncovered = ctx.live.community.as_ref().map(|s| s.uncovered.as_slice()).unwrap_or_default();
        for u in rules::uncovered_for(t, uncovered) {
            ui.label(RichText::new(uncovered_text(u)).color(widgets::warning()));
        }
    });
    settings_editor(ui, ctx, p, t, None, &more, in_group);
    variants_section(ui, ctx, p, t);
}

/// The editor of the entry at `p` alone (as on the cards of an app with several entries).
#[cfg(test)]
fn rule_editor(ui: &mut Ui, ctx: &mut Ctx<'_>, p: &KeyPath) {
    let Some(t) = ctx.doc.effective_value(p).and_then(Value::as_table).cloned() else { return };
    widgets::problem_icon(ui, ctx, p);
    entry_editor(ui, ctx, p, &t, true);
}

/// The label of a condition row.
fn condition_label(key: &str) -> &'static str {
    match key {
        "exe" => "Executable",
        "class" => "Window class",
        "title" => "Title",
        _ => "Executable path",
    }
}

/// Rows of conditions (operator, text, suggestions; lists and nested conditions as before);
/// `required`: the labels have the required mark with this tooltip.
fn conditions_grid(ui: &mut Ui, ctx: &mut Ctx<'_>, p: &KeyPath, keys: &[&str], required: Option<&str>) {
    if keys.is_empty() {
        return;
    }
    widgets::grid(ui, (p, "matchers", keys.first()), |ui| {
        for key in keys {
            let kp = p.key(*key);
            let description = ctx.doc.schema_arc().node_at(&kp, None).and_then(|n| n.description().map(str::to_owned));
            let editor = |ui: &mut Ui, ctx: &mut Ctx<'_>| {
                let current = ctx.value(&kp);
                matcher_editor(ui, ctx, &kp, current.as_ref());
            };
            let (label, description) = (condition_label(key), description.as_deref());
            match required {
                Some(hint) => widgets::required_row(ui, ctx, &kp, label, description, hint, editor),
                None => widgets::row(ui, ctx, &kp, label, description, editor),
            }
        }
    });
}

/// "All must match" / "Any one matches" for the conditions of an entry or variant on its class,
/// title and path (`match`), shown when it sets two or more of them (`whose`: "of the app",
/// "of this variant").
fn conditions_match_choice(ui: &mut Ui, ctx: &mut Ctx<'_>, p: &KeyPath, t: &Table, whose: &str) {
    let set = ["class", "title", "path"].iter().filter(|k| t.contains_key(**k)).count();
    let any = t.get("match").and_then(Value::as_str) == Some("any");
    if set < 2 && !any {
        return;
    }
    let kp = p.key("match");
    ui.horizontal(|ui| {
        ui.label(format!("Conditions {whose}:"));
        let options = [
            (false, "All must match".to_owned(), "Class, title and path conditions must all match".to_owned()),
            (true, "Any one matches".to_owned(), "One of the class, title and path conditions is enough".to_owned()),
        ];
        match widgets::segmented(ui, &any, &options).0 {
            Some(true) => ctx.set(&kp, Value::String("any".into())),
            Some(false) => ctx.reset(&kp),
            None => {}
        }
        widgets::problem_icon(ui, ctx, &kp);
    });
}

/// "Matches N open windows" (the names as tooltip) with the button that refreshes the windows.
fn live_line(ui: &mut Ui, ctx: &mut Ctx<'_>, result: Result<Vec<usize>, String>) {
    ui.horizontal(|ui| {
        let hint = "Ask Tessera for the open windows again";
        if icons::icon_button(ui, true, Symbol::RefreshCw, hint, icons::SIZE_SMALL, true).clicked() {
            ctx.act(Action::Job(Job::FetchState));
        }
        if ctx.live.snapshot_pending {
            ui.spinner();
        }
        match result {
            Err(e) => {
                ui.label(RichText::new(e).color(widgets::error()));
            }
            Ok(_) if ctx.live.windows.is_empty() => {
                let text =
                    ctx.live.snapshot_error.as_deref().unwrap_or("Start Tessera to see which open windows match.");
                widgets::help_line(ui, text);
            }
            Ok(m) => {
                let names: Vec<String> = m
                    .iter()
                    .filter_map(|i| ctx.live.windows.get(*i))
                    .map(|w| format!("{} \"{}\"", w.exe, w.title))
                    .collect();
                let text = match names.len() {
                    0 => "Matches none of the open windows".to_owned(),
                    1 => "Matches 1 open window".to_owned(),
                    n => format!("Matches {n} open windows"),
                };
                let resp = ui.label(RichText::new(text).size(theme::SMALL_SIZE).weak());
                if !names.is_empty() {
                    resp.on_hover_text(names.join("\n"));
                }
            }
        }
    });
}

/// The settings of an entry (`app`: `None`) or of a window variant of the entry `app`: the
/// behaviour, then only what applies to it, the keys that are set without effect, and "More
/// options" (`conditions`: the entry's own extra conditions shown there). The blocks are cards
/// below strong titles; `nested` (on a card already) without cards of their own.
fn settings_editor(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    p: &KeyPath,
    t: &Table,
    app: Option<&Table>,
    conditions: &[&str],
    nested: bool,
) {
    behaviour_choice(ui, ctx, p, t, app);
    let a = app.map_or_else(|| Applies::of_app(t), |app| Applies::of_variant(app, t));
    match a.behaviour {
        Behaviour::Ignore => widgets::hint(ui, "Tessera leaves these windows alone."),
        b => {
            if b != Behaviour::Scratchpad {
                block(ui, ctx, nested, None, WHERE_THEY_GO, |ui, ctx| {
                    placement(ui, ctx, p, t, app, a);
                    if !matches!(b, Behaviour::Float) {
                        generic::fields(ui, ctx, p, &["slot", "stack"]);
                    }
                });
            }
            if matches!(b, Behaviour::Float | Behaviour::Scratchpad) {
                block(ui, ctx, nested, None, SIZE_AND_POSITION, |ui, ctx| size_and_position(ui, ctx, p, t, app, b));
            }
        }
    }
    no_effect_box(ui, ctx, p, t, a);
    more_options(ui, ctx, p, t, app, a, conditions, nested);
}

/// Writes the behaviour `choice` (`None`: "Same as app") into the entry or variant `t` at `p`
/// (one undo step).
fn choose_behaviour(ctx: &mut Ctx<'_>, p: &KeyPath, t: &Table, choice: Option<Behaviour>, take: bool) {
    let mut new = t.clone();
    app_rules::write_behaviour(&mut new, choice, take);
    set_table(ctx, p, new);
}

/// "What happens with its windows": the quick-choice tiles of an app or group (Tessera decides,
/// i.e. no behaviour set, Tile, Float, Scratchpad, Ignore); a window variant (`app`: its app) has
/// the same choice as a compact segmented row that starts with "Same as app".
fn behaviour_choice(ui: &mut Ui, ctx: &mut Ctx<'_>, p: &KeyPath, t: &Table, app: Option<&Table>) {
    let Some(app) = app else {
        kit::section_title(ui, None, WHAT_HAPPENS, None);
        let current = app_rules::read_behaviour(t);
        let choices: Vec<kit::Choice<'_, Behaviour>> = Behaviour::ALL
            .iter()
            .map(|b| kit::Choice { value: *b, title: b.label(), description: behaviour_description(*b) })
            .collect();
        let picked = ui.scope(|ui| kit::quick_choice(ui, &choices, Some(&current.behaviour)));
        ctx.take_highlight(&p.key("action"), &picked.response);
        ctx.take_highlight(&p.key("scratchpad"), &picked.response);
        if let Some(choice) = picked.inner {
            choose_behaviour(ctx, p, t, Some(choice), current.take_skipped);
        }
        return;
    };
    let current: Option<BehaviourState> = app_rules::variant_behaviour(t);
    let inherited = app_rules::read_behaviour(app).behaviour;
    let mut options: Vec<(Option<Behaviour>, String, String)> =
        vec![(None, "Same as app".into(), format!("Behave like the app ({}).", inherited.label()))];
    options.extend(Behaviour::ALL.iter().map(|b| (Some(*b), b.label().to_owned(), b.hint().to_owned())));
    kit::section_title(ui, None, WHAT_HAPPENS_VARIANT, None);
    let (chosen, resp) = widgets::segmented(ui, &current.map(|c| c.behaviour), &options);
    ctx.take_highlight(&p.key("action"), &resp);
    ctx.take_highlight(&p.key("scratchpad"), &resp);
    if let Some(choice) = chosen {
        choose_behaviour(ctx, p, t, choice, current.is_some_and(|c| c.take_skipped));
    }
}

/// "Where they go": monitor, workspace, keep there, follow (the rows of its block).
fn placement(ui: &mut Ui, ctx: &mut Ctx<'_>, p: &KeyPath, t: &Table, app: Option<&Table>, a: Applies) {
    let mut keys = vec!["monitor"];
    if app_rules::no_effect("workspace", a).is_none() {
        keys.push("workspace");
    }
    generic::fields(ui, ctx, p, &keys);
    if app_rules::no_effect("enforce", a).is_none() {
        let inherited = app.and_then(|x| x.get("enforce")).and_then(Value::as_str);
        let mut on = t.get("enforce").and_then(Value::as_str).or(inherited) == Some("always");
        let resp = widgets::checkbox(ui, &mut on, "Move it back when it shows up elsewhere").on_hover_text(
            "enforce = \"always\": the placement applies whenever the window shows up, not only when it opens.",
        );
        ctx.take_highlight(&p.key("enforce"), &resp);
        if resp.changed() {
            let mut new = t.clone();
            match (on, inherited == Some("always")) {
                (true, _) => new.insert("enforce".into(), Value::String("always".into())),
                (false, true) => new.insert("enforce".into(), Value::String("initial".into())),
                (false, false) => new.remove("enforce"),
            };
            set_table(ctx, p, new);
        }
    }
    if app_rules::no_effect("follow", a).is_none() {
        bool_switch(ui, ctx, p, t, app, "follow", ("Switch to the workspace when it opens", "follow = true"));
    }
}

/// A check box for the optional boolean `key`: on writes `true`; off removes it, or writes `false`
/// in a variant whose app sets `true`.
fn bool_switch(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    p: &KeyPath,
    t: &Table,
    app: Option<&Table>,
    key: &str,
    (text, hint): (&str, &str),
) {
    let inherited = app.and_then(|x| x.get(key)).and_then(Value::as_bool) == Some(true);
    let mut on = t.get(key).and_then(Value::as_bool).unwrap_or(inherited);
    let resp = widgets::checkbox(ui, &mut on, text).on_hover_text(hint);
    ctx.take_highlight(&p.key(key), &resp);
    if resp.changed() {
        let mut new = t.clone();
        if on {
            new.insert(key.into(), Value::Boolean(true));
        } else if inherited {
            new.insert(key.into(), Value::Boolean(false));
            // A variant that floats only because of `sticky` keeps floating.
            if key == "sticky"
                && app_rules::read_behaviour(t).behaviour == Behaviour::Float
                && app_rules::read_behaviour(&new).behaviour != Behaviour::Float
            {
                new.insert("action".into(), Value::String("float".into()));
            }
        } else {
            app_rules::remove_keeping_behaviour(&mut new, key);
        }
        set_table(ctx, p, new);
    }
}

/// "Size and position" of floating and scratchpad windows (and "On every workspace" for floating).
fn size_and_position(ui: &mut Ui, ctx: &mut Ctx<'_>, p: &KeyPath, t: &Table, app: Option<&Table>, b: Behaviour) {
    let mut fixed = t.contains_key("geometry");
    let resp = widgets::checkbox(ui, &mut fixed, "Fixed position and size")
        .on_hover_text("geometry: the size and position of the window (not set: its own)");
    ctx.take_highlight(&p.key("geometry"), &resp);
    if resp.changed() {
        let mut new = t.clone();
        if fixed {
            let mut g = Table::new();
            g.insert("width".into(), Value::String("50%".into()));
            g.insert("height".into(), Value::String("50%".into()));
            new.insert("geometry".into(), Value::Table(g));
        } else {
            app_rules::remove_keeping_behaviour(&mut new, "geometry");
        }
        set_table(ctx, p, new);
    }
    if t.contains_key("geometry") {
        ui.indent((p, "geometry"), |ui| generic::fields(ui, ctx, &p.key("geometry"), &["width", "height", "x", "y"]));
    }
    if b == Behaviour::Float {
        let hint = "sticky = true: the windows stay visible on every workspace of their monitor.";
        bool_switch(ui, ctx, p, t, app, "sticky", ("On every workspace", hint));
    }
}

/// The keys that are set but have no effect with the behaviour, each with **Remove**.
fn no_effect_box(ui: &mut Ui, ctx: &mut Ctx<'_>, p: &KeyPath, t: &Table, a: Applies) {
    let keys: Vec<(&str, String)> = app_rules::BEHAVIOUR_DEPENDENT
        .iter()
        .filter(|k| t.contains_key(**k))
        .filter_map(|k| app_rules::no_effect(k, a).map(|reason| (*k, reason)))
        .collect();
    if keys.is_empty() {
        return;
    }
    let mut remove: Option<&str> = None;
    widgets::dashed_box(ui, |ui| {
        ui.label(RichText::new("Set, but without effect:").strong().color(widgets::warning()));
        widgets::grid(ui, (p, "no-effect"), |ui| {
            for (k, reason) in &keys {
                let kp = p.key(*k);
                widgets::label_with_help(ui, ctx, &kp, &generic::label_of(&kp), Some(reason), None);
                ui.horizontal(|ui| {
                    let shown = t.get(*k).map(value::display_short).unwrap_or_default();
                    ui.label(RichText::new(shown).monospace());
                    let button = egui::Button::new(s::REMOVE).small();
                    if ui.add(button).on_hover_text(s::NOT_USED_REMOVE_HINT).clicked() {
                        remove = Some(*k);
                    }
                    widgets::problem_icon(ui, ctx, &kp);
                });
                ui.end_row();
            }
        });
    });
    if let Some(k) = remove {
        let mut new = t.clone();
        app_rules::remove_keeping_behaviour(&mut new, k);
        set_table(ctx, p, new);
    }
}

/// "More options" (collapsed; its title says how many are set): always on top, title bar, focus
/// border, transparency, taking skipped windows, compatibility options, the entry's own conditions and
/// which variants apply. Its rows are on a card (`nested`: on the card it is on already).
#[allow(clippy::too_many_arguments)]
fn more_options(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    p: &KeyPath,
    t: &Table,
    app: Option<&Table>,
    a: Applies,
    conditions: &[&str],
    nested: bool,
) {
    let styled = a.behaviour != Behaviour::Ignore;
    let has_variants = t.get(app_rules::VARIANTS).and_then(Value::as_array).is_some_and(|v| !v.is_empty());
    let windows_match = app.is_none() && (has_variants || t.contains_key(app_rules::WINDOWS_MATCH));
    let mut keys: Vec<&str> = Vec::new();
    if styled {
        keys.extend(app_rules::STYLE_KEYS);
        keys.extend(["options", "action"]);
    }
    keys.extend(conditions);
    if windows_match {
        keys.push(app_rules::WINDOWS_MATCH);
    }
    if keys.is_empty() {
        return;
    }
    let set = keys
        .iter()
        .filter(|k| match **k {
            "action" => t.get("action").and_then(Value::as_str) == Some("manage"),
            "options" => t.get("options").and_then(Value::as_array).is_some_and(|o| !o.is_empty()),
            k => t.contains_key(k),
        })
        .count();
    let title = if set == 0 { s::MORE_OPTIONS.to_owned() } else { format!("{} ({set} set)", s::MORE_OPTIONS) };
    let open = keys.iter().filter(|k| **k != "action").any(|k| ctx.highlight_inside(&p.key(*k))).then_some(true);
    ui.add_space(theme::GROUP_GAP);
    widgets::more_options(ui, (p, "more"), &title, open, |ui| {
        if nested {
            more_options_rows(ui, ctx, p, t, app, conditions, styled, windows_match);
        } else {
            kit::card(ui, |ui| more_options_rows(ui, ctx, p, t, app, conditions, styled, windows_match));
        }
    });
}

/// The rows of [`more_options`].
#[allow(clippy::too_many_arguments)]
fn more_options_rows(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    p: &KeyPath,
    t: &Table,
    app: Option<&Table>,
    conditions: &[&str],
    styled: bool,
    windows_match: bool,
) {
    if styled {
        generic::fields(ui, ctx, p, &app_rules::STYLE_KEYS);
        take_switch(ui, ctx, p, t, app);
        generic::fields(ui, ctx, p, &["options"]);
    }
    if !conditions.is_empty() {
        let any = t.get("match").and_then(Value::as_str) == Some("any");
        let intro = if any {
            "One of them must match, in addition to the executable."
        } else {
            "All of them must match, in addition to the executable."
        };
        kit::section_title(ui, None, "The app's own extra conditions", Some(intro));
        conditions_grid(ui, ctx, p, conditions, None);
        conditions_match_choice(ui, ctx, p, t, "of the app");
    }
    if windows_match {
        windows_match_choice(ui, ctx, p, t);
    }
}

/// "Also take windows Tessera normally skips" (`action = "manage"`).
fn take_switch(ui: &mut Ui, ctx: &mut Ctx<'_>, p: &KeyPath, t: &Table, app: Option<&Table>) {
    let state = if app.is_some() { app_rules::variant_behaviour(t) } else { Some(app_rules::read_behaviour(t)) };
    let Some(state) = state else { return };
    let reason = app_rules::take_unavailable(t, state.behaviour);
    let mut on = state.take_skipped;
    let resp = ui
        .add_enabled_ui(reason.is_none() || on, |ui| {
            widgets::checkbox(ui, &mut on, "Also take windows Tessera normally skips (popups, tool windows)")
        })
        .inner;
    let resp = match reason {
        Some(r) => resp.on_disabled_hover_text(r).on_hover_text(r),
        None => resp.on_hover_text("action = \"manage\""),
    };
    if resp.changed() {
        choose_behaviour(ctx, p, t, Some(state.behaviour), on);
    }
}

/// Which window variants apply: all matching ones in order, or only the first.
fn windows_match_choice(ui: &mut Ui, ctx: &mut Ctx<'_>, p: &KeyPath, t: &Table) {
    let kp = p.key(app_rules::WINDOWS_MATCH);
    let first = t.get(app_rules::WINDOWS_MATCH).and_then(Value::as_str) == Some("first");
    ui.horizontal(|ui| {
        let resp = ui.label("Which variants apply:");
        ctx.take_highlight(&kp, &resp);
        if widgets::radio(ui, !first, "all matching, in order").clicked() && first {
            ctx.reset(&kp);
        }
        if widgets::radio(ui, first, "only the first matching").clicked() && !first {
            ctx.set(&kp, Value::String("first".into()));
        }
        widgets::problem_icon(ui, ctx, &kp);
    });
}

// ---------------------------------------------------------------------------------------------
// Window variants
// ---------------------------------------------------------------------------------------------

/// The title of a variant's card: `Settings: When title starts with "x" → Float`.
fn variant_title(v: &Table) -> String {
    let condition = rules::variant_condition_text(v);
    let mut effect =
        app_rules::variant_behaviour(v).map_or_else(|| "Same as app".to_owned(), |b| b.behaviour.label().to_owned());
    if let Some(place) = app_rules::placement_text(v) {
        effect = format!("{effect} · {place}");
    }
    // The other keys it sets, so that a variant that only changes the style does not read as
    // if it changed nothing.
    let flag = |key: &str, on: &str, off: &str| match v.get(key).and_then(Value::as_bool) {
        Some(true) => Some(on.to_owned()),
        Some(false) => Some(off.to_owned()),
        None => None,
    };
    let extras = [
        flag("transparency", "transparency on", "no transparency"),
        flag("border", "border on", "no border"),
        flag("titlebar", "title bar on", "no title bar"),
        flag("always_on_top", "always on top", "not on top"),
        v.get("stack").and_then(Value::as_str).map(str::trim).filter(|g| !g.is_empty()).map(|g| format!("stack {g}")),
        v.get("slot").and_then(Value::as_integer).map(|s| format!("position {s}")),
        v.get("options").and_then(Value::as_array).filter(|o| !o.is_empty()).map(|_| "options".to_owned()),
    ];
    for extra in extras.into_iter().flatten() {
        effect = format!("{effect} · {extra}");
    }
    let name = v.get("name").and_then(Value::as_str).map(str::trim).filter(|n| !n.is_empty());
    match name {
        Some(n) => format!("{n}: When {condition} → {effect}"),
        None => format!("When {condition} → {effect}"),
    }
}

fn variants_section(ui: &mut Ui, ctx: &mut Ctx<'_>, p: &KeyPath, t: &Table) {
    let vp = p.key(app_rules::VARIANTS);
    let variants: Vec<Value> = t.get(app_rules::VARIANTS).and_then(Value::as_array).cloned().unwrap_or_default();
    let title = format!("Window variants ({})", variants.len());
    kit::section_title(ui, Some((&mut *ctx, &vp)), &title, None);
    widgets::problem_icon(ui, ctx, &vp);
    if variants.is_empty() {
        widgets::help_line(
            ui,
            "Windows of this app that behave differently, e.g. its settings dialog: a variant narrows the app \
             down by title or class and changes what it sets.",
        );
    }
    let len = variants.len();
    let mut chosen: Option<(usize, RuleAction)> = None;
    for (j, v) in variants.iter().enumerate() {
        let Some(vt) = v.as_table() else { continue };
        let path = vp.index(j);
        let title = widgets::marked(RichText::new(variant_title(vt)), ctx.doc.worst_under(&path));
        let action = generic::collapsing_with_menu(
            ui,
            ctx,
            &path,
            title,
            false,
            |ui, _| widgets::menu(ui, &rule_items(j, len, "Remove variant")),
            |ui, ctx| variant_editor(ui, ctx, &path, t, j, vt),
        );
        if let Some(a) = action {
            chosen = Some((j, a));
        }
    }
    match chosen {
        Some((_, RuleAction::Element(widgets::ElementOp::Remove))) if len == 1 => ctx.reset(&vp),
        Some((j, RuleAction::Element(op))) => widgets::apply_element_op(ctx, &vp, j, op),
        Some((j, RuleAction::Duplicate)) => ctx.insert(&vp, j + 1, variants[j].clone()),
        None => {}
    }
    add_variant(ui, ctx, p, t, len);
}

fn variant_editor(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, app: &Table, j: usize, v: &Table) {
    generic::fields(ui, ctx, path, &["name"]);
    conditions_grid(ui, ctx, path, &["title", "class", "path"], Some(s::REQUIRED_ONE_OF_HINT));
    conditions_match_choice(ui, ctx, path, v, "of this variant");
    if !["title", "class", "path"].iter().any(|k| v.contains_key(*k)) {
        ui.label(RichText::new("A window variant needs a title, class or path condition.").color(widgets::error()));
    }
    live_line(ui, ctx, rules::variant_matching_windows(app, j, &ctx.live.windows));
    let uncovered = ctx.live.community.as_ref().map(|s| s.uncovered.as_slice()).unwrap_or_default();
    for u in rules::uncovered_for_variant(app, j, uncovered) {
        ui.label(RichText::new(uncovered_text(u)).color(widgets::warning()));
    }
    settings_editor(ui, ctx, path, v, Some(app), &[], true);
}

/// "+ Add variant": from an open window of the app (its title or class), or empty.
fn add_variant(ui: &mut Ui, ctx: &mut Ctx<'_>, p: &KeyPath, t: &Table, len: usize) {
    let live = ctx.live;
    let mut base = t.clone();
    base.remove(app_rules::VARIANTS);
    base.remove(app_rules::WINDOWS_MATCH);
    let open = rules::matching_windows(&base, &live.windows).unwrap_or_default();
    let (_, inner) = icons::menu_button(ui, Symbol::Plus, Some("Add variant"), "", false, |ui| {
        ui.set_min_width(2.0 * theme::MENU_MIN_WIDTH);
        let mut picked = None;
        if open.is_empty() {
            ui.label(RichText::new("No open window of this app (refresh the window list).").weak());
        }
        for w in open.iter().take(20).filter_map(|i| live.windows.get(*i)) {
            ui.horizontal(|ui| {
                let title: String = w.title.chars().take(50).collect();
                if ui.button(format!("Title \"{title}\"")).clicked() {
                    picked = Some(rules::variant_for_window(w, VariantBy::Title));
                    ui.close();
                }
                if !w.class.is_empty() && ui.button(format!("Class {}", w.class)).clicked() {
                    picked = Some(rules::variant_for_window(w, VariantBy::Class));
                    ui.close();
                }
            });
        }
        ui.separator();
        if ui.button("Empty variant (type its condition)").clicked() {
            let mut v = Table::new();
            v.insert("title".into(), Value::String(String::new()));
            picked = Some(v);
            ui.close();
        }
        picked
    });
    if let Some(v) = inner.and_then(|i| i.inner) {
        ctx.insert(&p.key(app_rules::VARIANTS), len, Value::Table(v));
    }
}

/// An action of the "⋯" menu of a rule or variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RuleAction {
    Element(widgets::ElementOp),
    Duplicate,
}

/// The "⋯" menu of the element `index` of `len`: move up, move down, duplicate, remove (`remove`
/// is its label).
pub(crate) fn rule_items(index: usize, len: usize, remove: &str) -> Vec<MenuItem<RuleAction>> {
    let mut items: Vec<MenuItem<RuleAction>> = widgets::element_items(index, len, remove)
        .into_iter()
        .map(|i| MenuItem {
            action: RuleAction::Element(i.action),
            label: i.label,
            disabled: i.disabled,
            hint: i.hint,
            separator: i.separator,
        })
        .collect();
    let at = items.len() - 1;
    items.insert(at, MenuItem::new(RuleAction::Duplicate, s::DUPLICATE).hint("Add a copy below this one"));
    items
}

// ---------------------------------------------------------------------------------------------
// Community rules
// ---------------------------------------------------------------------------------------------

/// The summary on the tile of the community rules: on or off, how many rules, when they were
/// downloaded.
fn community_summary(ctx: &Ctx<'_>) -> Vec<kit::Part> {
    let enabled = community_path().key("enabled");
    let mut parts = vec![kit::Part::of(ctx, &enabled, super::pages::short, "on")];
    if ctx.doc.effective_value(&enabled).and_then(Value::as_bool) == Some(false) {
        return parts;
    }
    let status = ctx.live.community.as_ref().filter(|s| s.enabled);
    let list = ctx.live.community_list.as_ref();
    let count = status.map(|s| s.rules).or_else(|| list.map(crate::community::CommunityList::rule_count));
    parts.push(match count {
        Some(1) => kit::Part::set("1 rule"),
        Some(n) => kit::Part::set(format!("{n} rules")),
        None => kit::Part::unset("not downloaded yet"),
    });
    if let Some(t) = status.and_then(|s| s.downloaded_at).or_else(|| list.map(|l| l.fetched_at)) {
        parts.push(kit::Part::set(format!("updated {}", relative_time(t, unix_now()))));
    }
    parts
}

fn community_path() -> KeyPath {
    KeyPath::parse("community_rules")
}

/// How a download address of the community rules is shown: the built-in one as "the community
/// list" (it names the program the list comes from), any other as it is.
fn address_text(url: &str) -> &str {
    if url.trim() == DEFAULT_URL { COMMUNITY_LIST } else { url }
}

/// The subpage of the community rules: the switch with the status and "Update now", the download
/// settings, the exclusions and the searchable, read-only list whose entries can be excluded.
fn community_page(ui: &mut Ui, ctx: &mut Ctx<'_>, sub: &Sub) {
    let path = community_path();
    kit::sub_header(ui, ctx, Page::Rules, sub, Some(COMMUNITY_DESCRIPTION));
    kit::section_at(ui, ctx, &path, "Status", None, |ui, ctx| {
        enabled_row(ui, ctx);
        community_status(ui, ctx);
    });
    kit::section(ui, "Download", None, |ui| {
        generic::fields(ui, ctx, &path, &["interval_hours"]);
        url_row(ui, ctx);
    });
    kit::section(ui, "Exclusions", None, |ui| generic::fields(ui, ctx, &path, &["exclude"]));
    community_list(ui, ctx);
}

/// The switch of the community rules (`community_rules.enabled`).
fn enabled_row(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let kp = community_path().key("enabled");
    let on = ctx.doc.effective_value(&kp).and_then(Value::as_bool).unwrap_or(true);
    let (label, help) = COMMUNITY_ENABLED;
    widgets::grid(ui, (&kp, "row"), |ui| {
        widgets::row_with_help(ui, ctx, &kp, label, Some(help), None, |ui, ctx| widgets::edit_bool(ui, ctx, &kp, on));
    });
}

/// The download address (`community_rules.url`): the built-in one is not shown (it names the
/// program the list comes from): the empty field says "the community list" instead.
fn url_row(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let kp = community_path().key("url");
    let current = ctx.doc.effective_value(&kp).and_then(Value::as_str).unwrap_or_default().to_owned();
    let shown = if current.trim() == DEFAULT_URL { String::new() } else { current };
    let help = s::setting_for(&kp).map(|(_, help)| help);
    let label = generic::label_of(&kp);
    widgets::grid(ui, (&kp, "row"), |ui| {
        widgets::row_with_help(ui, ctx, &kp, &label, help, None, |ui, ctx| {
            widgets::edit_string(ui, ctx, &kp, &shown, COMMUNITY_LIST);
        });
    });
}

fn community_status(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let now = unix_now();
    let status = ctx.live.community.clone();
    let checking = ctx.live.community_updating || status.as_ref().is_some_and(|s| s.checking);
    let preparing = status.as_ref().is_some_and(|s| s.preparing);
    ui.horizontal(|ui| {
        let reason = if !ctx.live.running() {
            Some(s::NEEDS_DAEMON)
        } else if status.as_ref().is_some_and(|s| !s.enabled) {
            Some("The community rules are switched off (save the switch first).")
        } else if checking {
            Some("A check is running.")
        } else {
            None
        };
        let button = ui
            .add_enabled(reason.is_none(), egui::Button::new("Update now"))
            .on_hover_text("Check for a new version of the community rules now")
            .on_disabled_hover_text(reason.unwrap_or_default());
        if button.clicked() {
            ctx.act(Action::Job(Job::UpdateCommunityRules));
        }
        if checking || preparing {
            ui.spinner();
        }
        let text = match (&status, &ctx.live.community_error) {
            _ if !ctx.live.running() => "Tessera is not running; the list shows the last download.".to_owned(),
            (Some(s), _) => status_text(s, now),
            (None, Some(e)) => format!("Status unknown: {e}"),
            (None, None) => "Asking Tessera…".to_owned(),
        };
        ui.label(text);
    });
    let Some(s) = status.filter(|_| ctx.live.running()) else { return };
    if let Some(e) = &s.last_error {
        let when = s.last_error_at.map(|t| format!(" ({})", relative_time(t, now))).unwrap_or_default();
        ui.label(
            RichText::new(format!("The last check failed{when}: {e}. The last good version stays in use."))
                .color(widgets::error()),
        );
    }
    if !s.skipped.is_empty() {
        let n = s.skipped.len();
        ui.label(RichText::new(format!("{n} community rule(s) could not be converted (hover for details).")).weak())
            .on_hover_text(s.skipped.join("\n"));
    }
    if !s.overridden.is_empty() {
        let n = s.overridden.len();
        let details: Vec<String> = s
            .overridden
            .iter()
            .map(|o| format!("{}: {} -> {}; your rule {} -> {}", o.entry, o.conditions, o.effect, o.by, o.instead))
            .collect();
        ui.label(RichText::new(format!("Your rules override {n} community rule(s) (hover for details).")).weak())
            .on_hover_text(details.join("\n"));
    }
    if !s.uncovered.is_empty() {
        let n = s.uncovered.len();
        let details: Vec<String> = s.uncovered.iter().map(uncovered_text).collect();
        ui.label(
            RichText::new(format!(
                "{n} community ignore rule(s) still apply to some windows of your rules (hover for details)."
            ))
            .color(widgets::warning()),
        )
        .on_hover_text(details.join("\n"));
    }
}

/// One community `ignore` that still applies to some windows of a rule of yours.
fn uncovered_text(u: &tessera_config::community::Uncovered) -> String {
    format!(
        "{}: {} -> ignore still applies to windows of your rule {}: it does not look at the {}. Add that condition \
         to your rule to manage these windows.",
        u.entry,
        u.conditions,
        u.by,
        u.missing.join(" and ")
    )
}

/// One line about the community rules in use.
fn status_text(s: &CommunityStatus, now: u64) -> String {
    if !s.enabled {
        return if s.locked { "Switched off by the machine policy." } else { "Switched off." }.to_owned();
    }
    let mut parts = vec![format!("{} rules from {} applications in use", s.rules, s.entries)];
    if s.preparing {
        parts.push("being updated".to_owned());
    }
    if s.excluded > 0 {
        parts.push(format!("{} excluded", s.excluded));
    }
    parts.push(match s.downloaded_at {
        Some(t) => format!("downloaded {} ({})", format_time(t), relative_time(t, now)),
        None => "not downloaded yet".to_owned(),
    });
    if let Some(t) = s.last_check {
        parts.push(format!("last check {}", relative_time(t, now)));
    }
    if let Some(t) = s.next_check.filter(|_| !s.checking) {
        parts.push(format!("next check {}", relative_time(t.max(now), now)));
    }
    parts.join(" · ")
}

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// An action of the "⋯" menu of a community entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExcludeOp {
    Exclude,
    Include,
}

/// The community entries in a section of their own (its title counts them).
fn community_list(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let title = ctx.live.community_list.as_ref().map_or_else(
        || "Community entries".to_owned(),
        |l| format!("Community entries ({} applications, {} rules)", l.entries.len(), l.rule_count()),
    );
    kit::section(ui, &title, None, |ui| community_entries(ui, ctx));
}

/// The searchable, read-only list of the community entries, each with a menu that excludes it.
fn community_entries(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let Some(list) = &ctx.live.community_list else {
        let text =
            ctx.live.community_list_error.as_deref().unwrap_or(
                "No community rules have been downloaded yet. Tessera downloads them shortly after it starts.",
            );
        widgets::hint(ui, text);
        return;
    };
    // A cache of another address is not in use (the daemon downloads the configured one).
    let url = ctx.doc.effective_value(&community_path().key("url")).and_then(Value::as_str).unwrap_or(DEFAULT_URL);
    if list.source != url {
        widgets::hint(
            ui,
            &format!(
                "The cached community rules come from {}, not from the configured address; they are not in use. \
                 Tessera downloads the configured file shortly after you save.",
                address_text(&list.source)
            ),
        );
        return;
    }
    let overridden = ctx.live.community.as_ref().map(|s| s.overridden.as_slice()).unwrap_or_default();
    let uncovered = ctx.live.community.as_ref().map(|s| s.uncovered.as_slice()).unwrap_or_default();
    let exclude_path = community_path().key("exclude");
    let strings = |v: Vec<Value>| -> Vec<String> { v.iter().filter_map(Value::as_str).map(str::to_owned).collect() };
    let effective = ctx.doc.effective_value(&exclude_path).and_then(Value::as_array).cloned().unwrap_or_default();
    let exclude = strings(effective);
    let own = strings(ctx.doc.own_items(&exclude_path));
    let locked = ctx.locked(&exclude_path);
    ui.add(widgets::field(&mut ctx.state.community_filter).hint_text("search").desired_width(180.0));
    widgets::hint(
        ui,
        "Read-only. An entry's menu button excludes it (community_rules.exclude) or includes it again; save to apply.",
    );
    let filter = ctx.state.community_filter.clone();
    let mut chosen: Option<(String, ExcludeOp)> = None;
    egui::ScrollArea::both().id_salt("community-list").max_height(420.0).show(ui, |ui| {
        let grid = egui::Grid::new("community-grid").striped(true).num_columns(3).spacing([16.0, 2.0]);
        grid.min_col_width(160.0).show(ui, |ui| {
            for entry in list.entries.iter().filter(|e| e.matches(&filter)) {
                let exclusion = entry.exclusion(&exclude);
                let mut name = RichText::new(&entry.name);
                if exclusion == Exclusion::Entry {
                    name = name.strikethrough().weak();
                }
                ui.vertical(|ui| {
                    ui.add(egui::Label::new(name).wrap_mode(egui::TextWrapMode::Extend));
                    match exclusion {
                        Exclusion::Entry => ui.label(RichText::new("excluded").small().weak()),
                        Exclusion::Partly(n) => ui.label(RichText::new(format!("{n} rule(s) excluded")).small().weak()),
                        Exclusion::None => ui.label(""),
                    };
                });
                ui.vertical(|ui| {
                    for rule in &entry.rules {
                        // Plain ASCII: the monospace font has no arrow glyph.
                        let mut text =
                            RichText::new(format!("{} -> {}", rule.conditions, rule.effect)).monospace().small();
                        let by = overridden
                            .iter()
                            .find(|o| o.entry == entry.name && o.conditions == rule.conditions)
                            .map(|o| format!("Overridden by your rule {} ({})", o.by, o.instead));
                        let still: Vec<String> = uncovered
                            .iter()
                            .filter(|u| u.entry == entry.name && u.conditions == rule.conditions)
                            .map(uncovered_text)
                            .collect();
                        if entry.rule_excluded(rule, &exclude) {
                            text = text.strikethrough().weak();
                        } else if !still.is_empty() {
                            text = text.color(widgets::warning());
                        } else if by.is_some() {
                            text = text.italics().weak();
                        }
                        let label = ui.add(egui::Label::new(text).wrap_mode(egui::TextWrapMode::Extend));
                        let hover: Vec<String> = by.into_iter().chain(still).collect();
                        if !hover.is_empty() {
                            label.on_hover_text(hover.join("\n"));
                        }
                    }
                });
                let by_name = exclude_positions(&own, &entry.name);
                let lock = locked.then_some("The machine policy sets community_rules.exclude.");
                let inherited = (!exclude_positions(&exclude, &entry.name).is_empty() && by_name.is_empty())
                    .then_some("Excluded by the machine defaults or policy.");
                let items = if by_name.is_empty() {
                    vec![
                        MenuItem::new(ExcludeOp::Exclude, "Exclude")
                            .disabled_if(lock.or(inherited))
                            .hint(format!("Add \"{}\" to community_rules.exclude", entry.name)),
                    ]
                } else {
                    vec![
                        MenuItem::new(ExcludeOp::Include, "Include again")
                            .disabled_if(lock)
                            .hint(format!("Remove \"{}\" from community_rules.exclude", entry.name)),
                    ]
                };
                if let Some(op) = widgets::menu(ui, &items) {
                    chosen = Some((entry.name.clone(), op));
                }
                ui.end_row();
            }
        });
    });
    match chosen {
        Some((name, ExcludeOp::Exclude)) => {
            ctx.insert(&exclude_path, own.len(), Value::String(name.clone()));
            ctx.act(Action::Notice(NoticeKind::Info, format!("\"{name}\" will be excluded once you save.")));
        }
        Some((name, ExcludeOp::Include)) => {
            // Remove from the end so that the positions stay valid.
            for i in exclude_positions(&own, &name).into_iter().rev() {
                ctx.remove(&exclude_path, i);
            }
        }
        None => {}
    }
}

/// The open windows' values offered for a condition on `key` (`exe` or `class`; none for the
/// title and the path).
fn condition_source(key: Option<&str>) -> Option<Source> {
    match key {
        Some("exe") => Some(Source::OpenExes),
        Some("class") => Some(Source::OpenClasses),
        _ => None,
    }
}

/// Editor of a window condition: operator, text (with the values of the open windows for the
/// executable and the class), "not" and case sensitivity. Several conditions are a list of such
/// rows that must all match (a list) or of which one must match (`{ any = [...] }`); conditions
/// that are nested deeper are edited as TOML text.
pub(crate) fn matcher_editor(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, current: Option<&Value>) {
    let key = path.last_key().map(str::to_owned);
    let source = condition_source(key.as_deref());
    let list = match current {
        Some(Value::Array(items)) => Some((items, ListMode::All)),
        Some(v) => rules::any_items(v).map(|items| (items, ListMode::Any)),
        None => None,
    };
    match (current, list) {
        (_, Some((items, mode))) => {
            let simple: Option<Vec<SimpleMatcher>> = items.iter().map(rules::simple_matcher).collect();
            match simple {
                Some(list) if !list.is_empty() => condition_list(ui, ctx, path, &list, mode, source),
                _ => widgets::edit_inline_toml(ui, ctx, path, current),
            }
        }
        (Some(v), None) if rules::simple_matcher(v).is_none() => widgets::edit_inline_toml(ui, ctx, path, current),
        _ => {
            let m = current.and_then(rules::simple_matcher);
            ui.horizontal(|ui| {
                condition_row(ui, ctx, path, m.as_ref(), source, true);
                if let Some(v) = current
                    && icons::icon_button(ui, true, Symbol::Plus, s::ADD_CONDITION_HINT, icons::SIZE_SMALL, true)
                        .clicked()
                {
                    ctx.set(path, Value::Array(vec![v.clone(), Value::String(String::new())]));
                }
            });
        }
    }
}

/// How the conditions of a list combine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ListMode {
    /// A list: every condition must match.
    All,
    /// `{ any = [...] }`: at least one condition must match.
    Any,
}

/// The value of a list of conditions in `mode`.
fn list_value(items: Vec<Value>, mode: ListMode) -> Value {
    match mode {
        ListMode::All => Value::Array(items),
        ListMode::Any => {
            let mut t = Table::new();
            t.insert("any".into(), Value::Array(items));
            Value::Table(t)
        }
    }
}

/// Several conditions on one property: one row each with a "⋯" menu (move, remove), a button
/// that adds another one, and the choice whether all of them or any one must match.
fn condition_list(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    path: &KeyPath,
    list: &[SimpleMatcher],
    mode: ListMode,
    source: Option<Source>,
) {
    let len = list.len();
    let items = if mode == ListMode::Any { path.key("any") } else { path.clone() };
    ui.vertical(|ui| {
        for (i, m) in list.iter().enumerate() {
            let p = items.index(i);
            ui.horizontal(|ui| {
                condition_row(ui, ctx, &p, Some(m), source, false);
                widgets::problem_icon(ui, ctx, &p);
                if let Some(op) = widgets::menu(ui, &widgets::element_items(i, len, "Remove this condition")) {
                    if op == widgets::ElementOp::Remove && len == 2 {
                        // Back to a single condition.
                        ctx.set(path, rules::matcher_value(&list[1 - i]));
                    } else if op == widgets::ElementOp::Remove && len == 1 {
                        // P15v3-N1: the last condition of a list (`["x"]` from the file): no
                        // condition on the property any more, not an empty list.
                        ctx.reset(path);
                    } else {
                        widgets::apply_element_op(ctx, &items, i, op);
                    }
                }
            });
        }
        ui.horizontal(|ui| {
            if icons::button(ui, true, Symbol::Plus, s::ADD, true).on_hover_text(s::ADD_CONDITION_HINT).clicked() {
                ctx.insert(&items, len, Value::String(String::new()));
            }
            let options = [
                (ListMode::All, "All must match".to_owned(), "Every condition of the list must match".to_owned()),
                (ListMode::Any, "Any one matches".to_owned(), "One condition of the list is enough".to_owned()),
            ];
            if let (Some(chosen), _) = widgets::segmented(ui, &mode, &options) {
                let values: Vec<Value> = list.iter().map(rules::matcher_value).collect();
                ctx.doc.end_edit();
                ctx.set(path, list_value(values, chosen));
                ctx.doc.end_edit();
            }
        });
    });
}

/// One condition at `path`: operator ("any value" removes it, where offered), text, the values of
/// `source`, "not" and case sensitivity.
fn condition_row(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    path: &KeyPath,
    m: Option<&SimpleMatcher>,
    source: Option<Source>,
    any: bool,
) {
    // "any value": no condition on the property (not "any" of a list).
    let shown = m.map_or("any value", |m| m.op.label());
    let mut chosen: Option<Option<MatchOp>> = None;
    widgets::combo((path, "op")).selected_text(widgets::value_text(shown, m.is_none())).width(110.0).show_ui(
        ui,
        |ui| {
            if any && ui.selectable_label(m.is_none(), widgets::unset_text("any value")).clicked() {
                chosen = Some(None);
            }
            for op in MatchOp::ALL {
                if ui.selectable_label(m.is_some_and(|m| m.op == op), op.label()).clicked() {
                    chosen = Some(Some(op));
                }
            }
        },
    );
    let empty = SimpleMatcher { op: MatchOp::Equals, text: String::new(), negate: false, case_sensitive: false };
    match chosen {
        Some(None) => ctx.reset(path),
        Some(Some(op)) => {
            let new = SimpleMatcher { op, ..m.cloned().unwrap_or_else(|| empty.clone()) };
            ctx.set(path, rules::matcher_value(&new));
        }
        None => {}
    }
    let mut edited = m.cloned();
    let resp = edited.as_mut().map(|e| ui.add(widgets::field(&mut e.text).desired_width(200.0)));
    // The executables or classes of the open windows (also for "any": picking one sets it).
    let picked = source.and_then(|src| {
        let found = choices::choices(src, path, &ctx.known());
        widgets::suggestions(ui, (path, "open"), &found)
    });
    if let Some(e) = edited.as_mut() {
        ui.toggle_value(&mut e.negate, "not").on_hover_text("Invert the condition");
        ui.toggle_value(&mut e.case_sensitive, "Aa").on_hover_text("Case-sensitive");
    }
    if let Some(Value::String(text)) = picked {
        let new = SimpleMatcher { text, ..edited.unwrap_or(empty) };
        ctx.doc.end_edit();
        ctx.set(path, rules::matcher_value(&new));
        ctx.doc.end_edit();
        return;
    }
    if let (Some(e), Some(m)) = (&edited, m)
        && e != m
    {
        ctx.set(path, rules::matcher_value(e));
    }
    if resp.is_some_and(|r| r.lost_focus()) {
        ctx.doc.end_edit();
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use tessera_config::community::{CACHE_VERSION, Cache, DEFAULT_URL};

    use super::super::test_support as ts;
    use super::*;
    use crate::backend::ipc::DaemonStatus;
    use crate::community::CommunityList;
    use crate::document::Document;
    use crate::ui::widgets::{Live, UiState};

    fn doc(text: &str) -> Document {
        ts::doc(text)
    }

    fn list() -> CommunityList {
        let text = r#"{"Steam": {"ignore": [{"kind": "Exe", "id": "steam.exe", "matching_strategy": "Equals"}]},
            "Zoom": {"floating": [{"kind": "Exe", "id": "Zoom.exe", "matching_strategy": "Equals"}]}}"#;
        let cache = Cache {
            version: CACHE_VERSION,
            source: DEFAULT_URL.into(),
            fetched_at: 1_700_000_000,
            checked_at: 1_700_000_000,
            etag: None,
            last_modified: None,
            entries: 2,
            text: text.into(),
        };
        CommunityList::from_cache(&cache).unwrap()
    }

    /// The app list and the app scroll on their own: the page is not put into the scroll area
    /// of the other pages, except its community rules subpage.
    #[test]
    fn the_app_list_and_the_app_scroll_on_their_own() {
        assert!(scrolls_itself(None));
        assert!(scrolls_itself(Some(&Sub::of("something else"))));
        assert!(!scrolls_itself(Some(&Sub::of(COMMUNITY))));
    }

    /// The page with the community section renders in every state (running or not, with and
    /// without a list, a failed check, a policy lock).
    #[test]
    fn the_community_section_renders() {
        let status = CommunityStatus {
            enabled: true,
            rules: 1,
            entries: 2,
            excluded: 1,
            downloaded_at: Some(1_700_000_000),
            last_check: Some(1_700_000_000),
            next_check: Some(1_700_086_400),
            last_error: Some("timed out".into()),
            last_error_at: Some(1_700_000_100),
            skipped: vec!["Odd.weird: unknown category".into()],
            overridden: vec![tessera_config::community::Overridden {
                entry: "Zoom".into(),
                conditions: "exe = \"Zoom.exe\"".into(),
                effect: "float".into(),
                by: "exe = \"zoom.exe\"".into(),
                instead: "tile".into(),
            }],
            uncovered: vec![tessera_config::community::Uncovered {
                entry: "Steam".into(),
                conditions: "exe = \"steam.exe\"".into(),
                by: "steam.exe".into(),
                missing: vec!["class".into()],
            }],
            preparing: true,
            ..CommunityStatus::default()
        };
        let mut other = list();
        other.source = "https://mirror.example/apps.json".into();
        let states = [
            (Some(DaemonStatus::Running { version: "1".into() }), Some(status.clone()), Some(list())),
            (Some(DaemonStatus::NotRunning), None, Some(list())),
            (None, None, None),
            (
                Some(DaemonStatus::Running { version: "1".into() }),
                Some(CommunityStatus { enabled: false, locked: true, ..status.clone() }),
                None,
            ),
            // The cache of another address.
            (Some(DaemonStatus::Running { version: "1".into() }), Some(status), Some(other)),
        ];
        for (daemon, community, list) in states {
            for text in [
                "[community_rules]\nexclude = [\"Steam\"]\n[[rules]]\nexe = \"steam.exe\"\n",
                "[community_rules]\nurl = \"https://mirror.example/apps.json\"\n",
            ] {
                let live = Live {
                    status: daemon.clone(),
                    community: community.clone(),
                    community_list: list.clone(),
                    ..Live::default()
                };
                // The page with the tile, then the subpage.
                for sub in [None, Some(Sub::of(COMMUNITY))] {
                    let mut d = doc(text);
                    let mut state = UiState { community_filter: "s".into(), sub: sub.clone(), ..UiState::default() };
                    let texts = ts::render(&mut d, &mut state, &live, page);
                    assert!(ts::shows(&texts, COMMUNITY_TITLE), "{texts:?}");
                    assert_eq!(state.sub, sub, "the subpage stays open");
                    assert!(!d.is_dirty(), "rendering changes nothing");
                    assert!(!names_a_program(&texts), "{texts:?}");
                    assert!(!ts::shows_part(&texts, DEFAULT_URL), "the built-in address is not shown: {texts:?}");
                    if sub.is_some() {
                        assert!(ts::shows(&texts, COMMUNITY_DESCRIPTION), "{texts:?}");
                        assert!(ts::shows(&texts, "Status") && ts::shows(&texts, "Download"), "{texts:?}");
                    }
                }
            }
        }
    }

    /// Whether one of `texts` names another program (they must not appear in the window).
    fn names_a_program(texts: &[String]) -> bool {
        texts.iter().map(|t| t.to_lowercase()).any(|t| ["komorebi", "yasb", "whkd"].iter().any(|n| t.contains(n)))
    }

    /// The community rules are the subpage `community` (everything of `[community_rules]`); the
    /// rules themselves stay on the page.
    #[test]
    fn locate_opens_the_community_subpage() {
        let d = doc(OBSIDIAN);
        let at = |p: &str| Page::Rules.locate(&KeyPath::parse(p), &d);
        for p in ["community_rules", "community_rules.url", "community_rules.exclude[0]", "community_rules.enabled"] {
            assert_eq!(at(p), Some(Sub::of(COMMUNITY)), "{p}");
        }
        for p in ["rules", "rules[0].exe", "rules[0].windows[1].class", "rules[1].apps[0]"] {
            assert_eq!(at(p), None, "{p}");
        }
        assert_eq!(Page::Rules.sub_title(&Sub::of(COMMUNITY), &d), COMMUNITY_TITLE);
    }

    /// The summary on the community tile: on (not set: grey), the number of rules (unknown: not
    /// downloaded yet, grey) and the time of the download; off alone when switched off.
    #[test]
    fn the_community_summary_marks_unset_parts() {
        let mut d = doc("");
        let mut state = UiState::default();
        let live = Live::default();
        let ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        assert_eq!(community_summary(&ctx), [kit::Part::unset("on"), kit::Part::unset("not downloaded yet")]);
        let live = Live { community_list: Some(list()), ..Live::default() };
        let ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        let parts = community_summary(&ctx);
        assert_eq!(parts[..2], [kit::Part::unset("on"), kit::Part::set("2 rules")]);
        assert!(parts[2].text.starts_with("updated ") && !parts[2].unset, "{parts:?}");
        let mut d = doc("[community_rules]\nenabled = false\n");
        let ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        assert_eq!(community_summary(&ctx), [kit::Part::set("off")]);
        assert_eq!(address_text(DEFAULT_URL), COMMUNITY_LIST);
        assert_eq!(address_text("https://x"), "https://x");
    }

    /// Draws the page in `egui_ctx` with `events` (a large screen, so that the detail is visible).
    fn page_frame(
        egui_ctx: &egui::Context,
        d: &mut Document,
        state: &mut UiState,
        live: &Live,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1600.0, 2000.0))),
            events,
            ..egui::RawInput::default()
        };
        egui_ctx.run(input, |c| {
            egui::CentralPanel::default().show(c, |ui| {
                let mut ctx = Ctx { doc: &mut *d, state: &mut *state, live };
                page(ui, &mut ctx);
            });
        })
    }

    /// The quick-choice tiles of an app write its behaviour: Float sets `action = "float"`,
    /// "Tessera decides" removes it again (not set), Scratchpad sets `scratchpad = true`.
    #[test]
    fn the_quick_choice_writes_the_action() {
        let mut d = doc("[[rules]]\nexe = \"a.exe\"\naction = \"tile\"\n");
        let mut state = UiState::default();
        let live = Live::default();
        let egui_ctx = ts::themed(egui::Theme::Dark);
        let p = KeyPath::parse("rules[0]");
        let click = |d: &mut Document, state: &mut UiState, title: &str| {
            let out = page_frame(&egui_ctx, d, state, &live, Vec::new());
            // The tile in the detail (right of the list, whose summary may say the same).
            let at = ts::drawn_texts(&out)
                .into_iter()
                .filter(|(t, _, _)| t == title)
                .max_by(|a, b| a.2.left().total_cmp(&b.2.left()))
                .map(|(_, _, r)| r.center())
                .unwrap_or_else(|| panic!("{title} not drawn"));
            for events in ts::click(at) {
                let _ = page_frame(&egui_ctx, d, state, &live, events);
            }
        };
        let _ = page_frame(&egui_ctx, &mut d, &mut state, &live, Vec::new());
        click(&mut d, &mut state, "Float");
        assert_eq!(d.user_value(&p.key("action")), Some(&Value::String("float".into())));
        click(&mut d, &mut state, Behaviour::Auto.label());
        assert_eq!(d.user_value(&p.key("action")), None, "not set");
        click(&mut d, &mut state, "Scratchpad");
        assert_eq!(d.user_value(&p.key("scratchpad")), Some(&Value::Boolean(true)));
        assert!(d.undo());
        assert_eq!(d.user_value(&p.key("scratchpad")), None, "one undo step");
    }

    /// No text the page draws names another program: the page with apps, groups and variants in
    /// every behaviour, and the community subpage.
    #[test]
    fn no_text_names_another_program() {
        let texts = [OBSIDIAN, GROUP, "", "[[rules]]\nexe = \"a.exe\"\naction = \"ignore\"\nworkspace = \"2\"\n"];
        let live = Live { community_list: Some(list()), ..Live::default() };
        for text in texts {
            for sub in [None, Some(Sub::of(COMMUNITY))] {
                let mut d = doc(text);
                let mut state = UiState { sub, ..UiState::default() };
                let drawn = ts::render(&mut d, &mut state, &live, page);
                assert!(!names_a_program(&drawn), "{text}: {drawn:?}");
                assert!(!d.is_dirty());
            }
        }
        for want in [DESCRIPTION, COMMUNITY_DESCRIPTION, COMMUNITY_LIST, COMMUNITY_ENABLED.0, COMMUNITY_ENABLED.1] {
            assert!(!names_a_program(&[want.to_owned()]), "{want}");
        }
    }

    /// The rule editor with the stack group field renders for rules with, without and with a
    /// blank group, and changes nothing by rendering.
    #[test]
    fn the_rule_editor_with_a_stack_group_renders() {
        let mut d = doc("[[rules]]\nexe = \"Discord.exe\"\nstack = \"chat\"\n[[rules]]\nexe = \"Telegram.exe\"\n\
             [[rules]]\nexe = \"x.exe\"\nstack = \" \"\n[[rules]]\nexe = \"Spotify.exe\"\nstack = \"media\"\n");
        let mut state = UiState::default();
        let live = Live::default();
        for i in 0..4 {
            let texts = ts::render(&mut d, &mut state, &live, |ui, ctx| {
                rule_editor(ui, ctx, &KeyPath::parse(&format!("rules[{i}]")));
            });
            assert!(ts::shows(&texts, s::STACK_GROUP), "{texts:?}");
        }
        assert!(!d.is_dirty(), "rendering changes nothing");
        assert_eq!(rules::stack_groups(d.effective()), ["chat", "media"]);
    }

    /// B11: the stack group is the generic choice of the groups in use (with "Other value…",
    /// emptying it removes the key); rendering it, also with the text field open, changes nothing.
    #[test]
    fn the_stack_group_is_a_choice_of_the_groups_in_use() {
        let mut d = doc("[[rules]]\nexe = \"Discord.exe\"\nstack = \"chat\"\n[[rules]]\nexe = \"Telegram.exe\"\n");
        let kp = KeyPath::parse("rules[1].stack");
        let schema = d.schema_arc();
        let node = schema.node_at(&kp, Some(d.user())).unwrap();
        let generic::Editor::Choice(spec) = generic::editor_for(node, &kp) else { panic!("a choice") };
        assert!(spec.optional && spec.source == Some(Source::StackGroups) && spec.other.is_some());
        let groups = choices::choices(Source::StackGroups, &kp, &choices::Known::config(d.effective()));
        assert_eq!(groups.items.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(), ["chat"]);
        // The stack group of a window variant offers the same groups.
        let vp = KeyPath::parse("rules[0].windows[0].stack");
        assert_eq!(choices::source_for(&vp), Some(Source::StackGroups));
        let mut state = UiState::default();
        state.custom_values.insert(kp.clone());
        let live = Live::default();
        ts::show(&mut d, &mut state, &live, |ui, ctx| rule_editor(ui, ctx, &KeyPath::parse("rules[1]")));
        assert!(!d.is_dirty(), "rendering changes nothing");
    }

    fn window(id: u64, exe: &str, class: &str, monitor: Option<usize>, workspace: Option<&str>) -> rules::OpenWindow {
        rules::OpenWindow {
            id,
            exe: exe.into(),
            class: class.into(),
            title: "Title".into(),
            location: String::new(),
            monitor,
            workspace: workspace.map(str::to_owned),
            floating: false,
        }
    }

    /// B9: the monitor of an app offers the monitors Tessera knows, without made-up monitors when
    /// the window manager reports none; the "Add app" picker lists the open windows.
    #[test]
    fn the_app_detail_offers_only_known_monitors() {
        let windows = vec![window(1, "firefox.exe", "MozillaWindowClass", Some(0), Some("web"))];
        let text = "[[monitors]]\nname = \"side\"\n[general]\ndefault_workspaces = [\"1\", \"web\"]\n\
                    [[rules]]\nexe = \"firefox.exe\"\naction = \"tile\"\n";
        let empty = Table::new();
        let at = KeyPath::parse("rules[0].monitor");
        let none = choices::choices(Source::Monitors, &at, &choices::Known::config(&empty));
        assert!(none.items.is_empty(), "no 'Monitor 0-2' without Tessera");
        let snapshot = tessera_core::StateSnapshot::default();
        for live in [
            Live { windows: windows.clone(), ..Live::default() },
            Live { windows: windows.clone(), snapshot: Some(snapshot.clone()), ..Live::default() },
        ] {
            let mut d = doc(text);
            let mut state = UiState { rule_adding: true, ..UiState::default() };
            let texts = ts::render(&mut d, &mut state, &live, |ui, ctx| {
                let offered = choices::choices(Source::Monitors, &at, &ctx.known());
                let values: Vec<Value> = offered.items.iter().map(|c| c.value.clone()).collect();
                assert_eq!(values, [Value::String("side".into())], "only the configured name");
                page(ui, ctx);
            });
            assert!(ts::shows(&texts, "Monitor") && ts::shows(&texts, "Matches 1 open window"), "{texts:?}");
            assert!(ts::shows(&texts, "or an open window:"), "the picker: {texts:?}");
            assert!(!d.is_dirty(), "rendering changes nothing");
        }
    }

    /// B10, B12: conditions offer the executables and classes of the open windows; several
    /// conditions that must all match are a list of simple rows (TOML only for nested ones).
    #[test]
    fn conditions_with_suggestions_and_lists() {
        assert_eq!(condition_source(Some("exe")), Some(Source::OpenExes));
        assert_eq!(condition_source(Some("class")), Some(Source::OpenClasses));
        assert_eq!(condition_source(Some("title")), None);
        let mut d = doc(
            "[[rules]]\nexe = [\"code.exe\", { contains = \"x\", negate = true }]\nclass = \"Chrome_WidgetWin_1\"\n\
             title = [[\"a\"], \"b\"]\n[[rules]]\nexe = \"a.exe\"\n",
        );
        let live = Live { windows: vec![window(1, "Code.exe", "Chrome_WidgetWin_1", None, None)], ..Live::default() };
        let mut state = UiState::default();
        for i in 0..2 {
            // A jump to the title opens "More options", where the entry's own conditions are.
            state.highlight = Some(KeyPath::parse(&format!("rules[{i}].title")));
            let texts = ts::render(&mut d, &mut state, &live, |ui, ctx| {
                rule_editor(ui, ctx, &KeyPath::parse(&format!("rules[{i}]")));
            });
            assert!(ts::shows(&texts, "Window class") && ts::shows(&texts, "Title"), "{texts:?}");
        }
        assert!(!d.is_dirty(), "rendering changes nothing");
        let exe = d.user_value(&KeyPath::parse("rules[0].exe")).cloned().unwrap();
        let list: Option<Vec<SimpleMatcher>> = exe.as_array().unwrap().iter().map(rules::simple_matcher).collect();
        assert_eq!(list.map(|l| l.len()), Some(2), "a list of simple conditions");
        let nested = d.user_value(&KeyPath::parse("rules[0].title")).cloned().unwrap();
        assert!(nested.as_array().unwrap().iter().any(|v| rules::simple_matcher(v).is_none()), "edited as TOML");
    }

    #[test]
    fn status_line() {
        let now = 1_700_000_000;
        let s = CommunityStatus {
            enabled: true,
            rules: 366,
            entries: 226,
            excluded: 2,
            downloaded_at: Some(now - 7200),
            last_check: Some(now - 60),
            next_check: Some(now + 86_000),
            ..CommunityStatus::default()
        };
        let text = status_text(&s, now);
        assert!(text.starts_with("366 rules from 226 applications in use · 2 excluded · downloaded "), "{text}");
        assert!(text.ends_with("(2 h ago) · last check 1 min ago · next check in 23 h"), "{text}");
        let off = CommunityStatus { enabled: false, locked: true, ..CommunityStatus::default() };
        assert_eq!(status_text(&off, now), "Switched off by the machine policy.");
        let never = CommunityStatus { enabled: true, ..CommunityStatus::default() };
        assert!(status_text(&never, now).contains("not downloaded yet"));
    }

    const OBSIDIAN: &str = "[[rules]]\nname = \"Obsidian\"\nexe = \"Obsidian.exe\"\naction = \"tile\"\nworkspace = \"Notes\"\n\
        [[rules.windows]]\nname = \"Settings\"\ntitle = { starts_with = \"Einstellungen - \" }\naction = \"float\"\n\
        [[rules.windows]]\nclass = \"Dialog\"\ntransparency = false\n\
        [[rules]]\nexe = \"chrome.exe\"\n";

    /// An app with window variants: the list, the app's settings and a card per variant, whose
    /// behaviour choice starts with "Same as app"; the live check counts the open windows.
    #[test]
    fn an_app_with_variants_renders() {
        let mut d = doc(OBSIDIAN);
        let windows = vec![
            rules::OpenWindow {
                title: "Einstellungen - Obsidian".into(),
                ..window(1, "Obsidian.exe", "Chrome", None, None)
            },
            window(2, "Obsidian.exe", "Dialog", None, None),
            window(3, "chrome.exe", "Chrome", None, None),
        ];
        let live = Live { windows, ..Live::default() };
        let mut state = UiState { rule_app: Some(AppKey::Exe("obsidian.exe".into())), ..UiState::default() };
        // Open both variant cards (egui remembers open sections in its context).
        let egui_ctx = egui::Context::default();
        theme::install(&egui_ctx);
        for j in 0..2 {
            state.highlight = Some(KeyPath::parse(&format!("rules[0].windows[{j}]")));
            let _ = ts::render_in(&egui_ctx, &mut d, &mut state, &live, page);
        }
        let texts = ts::render_in(&egui_ctx, &mut d, &mut state, &live, page);
        for want in [
            "Apps (2)",
            "Obsidian",
            "Tile · Notes · 2 variants",
            "chrome",
            "Window variants (2)",
            "Settings: When title starts with \"Einstellungen - \" → Float",
            "When class is \"Dialog\" → Same as app · no transparency",
            "Same as app",
            "Matches 2 open windows",
            "Matches 1 open window",
            "What happens with these windows",
        ] {
            assert!(ts::shows(&texts, want), "{want}: {texts:?}");
        }
        assert!(!d.is_dirty(), "rendering changes nothing");
    }

    /// Alternatives: a list of `any` conditions renders as rows with "Any one matches" chosen,
    /// a variant with two conditions offers "match", and a path condition renders in a variant.
    #[test]
    fn alternatives_render_and_switch() {
        let text = "[[rules]]\nname = \"Chrome\"\nexe = \"chrome.exe\"\n\
                    [[rules.windows]]\nname = \"Video\"\ntitle = { any = [{ contains = \"YouTube\" }, \"Twitch\"] }\n\
                    path = { contains = \"Chrome\" }\ntransparency = false\n";
        let mut d = doc(text);
        let live = Live::default();
        let mut state = UiState { rule_app: Some(AppKey::Exe("chrome.exe".into())), ..UiState::default() };
        let egui_ctx = egui::Context::default();
        theme::install(&egui_ctx);
        state.highlight = Some(KeyPath::parse("rules[0].windows[0].title"));
        let _ = ts::render_in(&egui_ctx, &mut d, &mut state, &live, page);
        let texts = ts::render_in(&egui_ctx, &mut d, &mut state, &live, page);
        for want in [
            "Video: When title (contains \"YouTube\" or is \"Twitch\") and path contains \"Chrome\" → Same as app · no transparency",
            "Any one matches",
            "All must match",
            "Conditions of this variant:",
            "Executable path",
        ] {
            assert!(ts::shows(&texts, want), "{want}: {texts:?}");
        }
        assert!(!d.is_dirty(), "rendering changes nothing");
        // Switching a list keeps its conditions; `match = "any"` is written and removed again.
        let title = KeyPath::parse("rules[0].windows[0].title");
        let items = vec![Value::String("a".into()), Value::String("b".into())];
        d.set(&title, list_value(items.clone(), ListMode::Any)).unwrap();
        assert_eq!(rules::any_items(d.user_value(&title).unwrap()).map(Vec::len), Some(2));
        d.set(&title, list_value(items, ListMode::All)).unwrap();
        assert!(d.user_value(&title).unwrap().is_array());
        let parsed: tessera_core::rules::Rule =
            d.effective_value(&KeyPath::parse("rules[0]")).cloned().unwrap().try_into().unwrap();
        assert_eq!(
            parsed.windows[0].path,
            Some(tessera_core::rules::Matcher::Pattern(tessera_core::rules::Pattern {
                contains: Some("Chrome".into()),
                ..tessera_core::rules::Pattern::default()
            }))
        );
    }

    /// `always_on_top` in an app group: counted under the group's "More options" and shown there.
    #[test]
    fn always_on_top_renders_for_app_groups() {
        let text = "[[rules]]\nname = \"Players\"\napps = [\"mpv.exe\", \"vlc.exe\"]\nalways_on_top = true\n";
        let mut d = doc(text);
        let live = Live::default();
        let mut state = UiState { rule_app: Some(AppKey::Group(0)), ..UiState::default() };
        let egui_ctx = egui::Context::default();
        theme::install(&egui_ctx);
        state.highlight = Some(KeyPath::parse("rules[0].always_on_top"));
        let _ = ts::render_in(&egui_ctx, &mut d, &mut state, &live, page);
        let texts = ts::render_in(&egui_ctx, &mut d, &mut state, &live, page);
        for want in ["More options (1 set)", s::ALWAYS_ON_TOP] {
            assert!(ts::shows(&texts, want), "{want}: {texts:?}");
        }
        assert!(!d.is_dirty(), "rendering changes nothing");
    }

    /// `always_on_top`: counted under "More options", its field shows there, and a variant that
    /// only changes it says so in its card's title.
    #[test]
    fn always_on_top_renders_in_more_options_and_in_variant_titles() {
        let text = "[[rules]]\nexe = \"pip.exe\"\nalways_on_top = true\ntitlebar = false\n\
                    [[rules.windows]]\nname = \"Settings\"\ntitle = \"Settings\"\nalways_on_top = false\n";
        let mut d = doc(text);
        let live = Live::default();
        let mut state = UiState { rule_app: Some(AppKey::Exe("pip.exe".into())), ..UiState::default() };
        let egui_ctx = egui::Context::default();
        theme::install(&egui_ctx);
        state.highlight = Some(KeyPath::parse("rules[0].always_on_top"));
        let _ = ts::render_in(&egui_ctx, &mut d, &mut state, &live, page);
        let texts = ts::render_in(&egui_ctx, &mut d, &mut state, &live, page);
        for want in [
            "More options (2 set)",
            s::ALWAYS_ON_TOP,
            "Settings: When title is \"Settings\" → Same as app · not on top",
        ] {
            assert!(ts::shows(&texts, want), "{want}: {texts:?}");
        }
        assert!(!d.is_dirty(), "rendering changes nothing");
    }

    fn render_rule(text: &str) -> Vec<String> {
        let mut d = doc(text);
        let mut state = UiState::default();
        let texts = ts::render(&mut d, &mut state, &Live::default(), page);
        assert!(!d.is_dirty(), "rendering changes nothing: {text}");
        texts
    }

    /// Each behaviour shows only what applies to it; keys set without effect are listed with the
    /// reason instead of being hidden.
    #[test]
    fn each_behaviour_shows_what_applies() {
        let base = "[[rules]]\nexe = \"a.exe\"\n";
        let ignore = render_rule(&format!("{base}action = \"ignore\"\nworkspace = \"2\"\n"));
        assert!(ts::shows(&ignore, "Tessera leaves these windows alone."));
        assert!(!ts::shows(&ignore, "Where they go") && ts::shows(&ignore, "no effect with Ignore"), "{ignore:?}");
        let scratch = render_rule(&format!("{base}scratchpad = true\n"));
        assert!(ts::shows(&scratch, "Size and position") && !ts::shows(&scratch, "Where they go"), "{scratch:?}");
        assert!(!ts::shows(&scratch, "On every workspace"));
        let float = render_rule(&format!("{base}action = \"float\"\nslot = 1\nworkspace = \"2\"\n"));
        for want in ["Where they go", "Size and position", "On every workspace", "no effect with Float"] {
            assert!(ts::shows(&float, want), "{want}: {float:?}");
        }
        assert!(ts::shows(&float, "Move it back when it shows up elsewhere"), "placed: {float:?}");
        let tile = render_rule(&format!("{base}action = \"tile\"\n"));
        assert!(ts::shows(&tile, "Position in the layout") && !ts::shows(&tile, "Size and position"), "{tile:?}");
        assert!(!ts::shows(&tile, "Move it back when it shows up elsewhere"), "not placed: {tile:?}");
        let auto = render_rule(base);
        assert!(ts::shows(&auto, "Where they go") && ts::shows(&auto, "Position in the layout"), "{auto:?}");
        let sticky = render_rule(&format!("{base}sticky = true\nworkspace = \"2\"\n"));
        assert!(ts::shows(&sticky, "no effect with \"On every workspace\""), "{sticky:?}");
        let more = render_rule(&format!("{base}titlebar = false\naction = \"manage\"\n"));
        assert!(ts::shows(&more, "More options (2 set)"), "{more:?}");
    }

    /// A behaviour chosen is one undo step, also when it changes several keys.
    #[test]
    fn choosing_a_behaviour_is_one_undo_step() {
        let mut d = doc("[[rules]]\nexe = \"a.exe\"\nscratchpad = true\naction = \"manage\"\n");
        let mut state = UiState::default();
        let live = Live::default();
        let p = KeyPath::parse("rules[0]");
        let t = d.user_value(&p).and_then(Value::as_table).cloned().unwrap();
        let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        choose_behaviour(&mut ctx, &p, &t, Some(Behaviour::Ignore), false);
        let t = ctx.doc.user_value(&p).and_then(Value::as_table).cloned().unwrap();
        assert_eq!(app_rules::read_behaviour(&t).behaviour, Behaviour::Ignore);
        choose_behaviour(&mut ctx, &p, &t, Some(Behaviour::Tile), false);
        assert_eq!(ctx.doc.user_value(&p.key("action")), Some(&Value::String("tile".into())));
        assert!(ctx.doc.undo());
        assert_eq!(ctx.doc.user_value(&p.key("action")), Some(&Value::String("ignore".into())));
        assert!(ctx.doc.undo());
        assert_eq!(ctx.doc.user_value(&p.key("scratchpad")), Some(&Value::Boolean(true)), "both keys back");
        assert_eq!(ctx.doc.user_value(&p.key("action")), Some(&Value::String("manage".into())));
    }

    /// Several entries of one app: one app in the list with "Combine into one app"; combining is
    /// one undo step. An unsafe group says why it cannot be combined.
    #[test]
    fn combining_the_rules_of_an_app() {
        let text = "[[rules]]\nexe = \"obs64.exe\"\naction = \"tile\"\n[[rules]]\nexe = \"OBS64.exe\"\ntitle = \"x\"\naction = \"float\"\n";
        let mut d = doc(text);
        let mut state = UiState::default();
        let live = Live::default();
        let texts = ts::render(&mut d, &mut state, &live, page);
        for want in ["Apps (1)", "Tile · 2 rules", "obs64 has 2 separate rules.", "Combine into one app"] {
            assert!(ts::shows(&texts, want), "{want}: {texts:?}");
        }
        assert!(!d.is_dirty());
        let own = d.own_items(&rules_path());
        let app = app_rules::apps(&own).remove(0);
        let combined = app_rules::combine(&own, &app.rules).unwrap();
        let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        combine_now(&mut ctx, &own, &app, combined);
        let rules = ctx.doc.user_value(&rules_path()).and_then(Value::as_array).cloned().unwrap();
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0]["windows"][0]["action"].as_str(), Some("float"));
        assert!(matches!(ctx.state.actions.last(), Some(Action::Notice(NoticeKind::Success, _))));
        assert!(ctx.doc.undo());
        assert_eq!(ctx.doc.user_value(&rules_path()).and_then(Value::as_array).map(Vec::len), Some(2), "one step");
        // An ignore that would no longer win: the reason instead of the button.
        let mut d = doc(
            "[[rules]]\nexe = \"a.exe\"\naction = \"ignore\"\n[[rules]]\nexe = \"a.exe\"\ntitle = \"x\"\naction = \"tile\"\n",
        );
        let texts = ts::render(&mut d, &mut UiState::default(), &live, page);
        assert!(ts::shows_part(&texts, "Combining would change what happens"), "{texts:?}");
    }

    /// A variant added to an entry, and a second one, are saved into the file (the patch keeps
    /// the rest of the text).
    #[test]
    fn added_variants_are_saved() {
        let text = "# chat\n[[rules]]\nexe = \"Discord.exe\" # main\naction = \"tile\"\n";
        let mut d = doc(text);
        let vp = KeyPath::parse("rules[0].windows");
        let w = window(1, "Discord.exe", "Chrome_WidgetWin_1", None, None);
        d.insert_element(&vp, 0, Value::Table(rules::variant_for_window(&w, VariantBy::Title))).unwrap();
        let out = d.render().unwrap();
        assert!(out.starts_with("# chat\n[[rules]]\nexe = \"Discord.exe\" # main\n"), "{out}");
        let back: Table = toml::from_str(&out).unwrap();
        assert_eq!(back["rules"][0]["windows"][0]["title"].as_str(), Some("Title"));
        let rule: tessera_core::rules::Rule = back["rules"][0].clone().try_into().unwrap();
        assert_eq!(rule.windows.len(), 1);
        let mut v = rules::variant_for_window(&w, VariantBy::Class);
        v.insert("action".into(), Value::String("float".into()));
        d.insert_element(&vp, 1, Value::Table(v)).unwrap();
        let back: Table = toml::from_str(&d.render().unwrap()).unwrap();
        assert_eq!(back["rules"][0]["windows"][1]["action"].as_str(), Some("float"));
    }

    const GROUP: &str = "[[rules]]\nexe = \"Discord.exe\"\naction = \"float\"\n\
        [[rules]]\nname = \"Chat\"\napps = [\"Discord.exe\", \"Telegram.exe\", { exe = \"slack.exe\", class = \"Chrome_WidgetWin_1\" }]\n\
        action = \"tile\"\nworkspace = \"Comms\"\n\
        [[rules.windows]]\nname = \"Calls\"\ntitle = { contains = \"Call\" }\naction = \"float\"\n\
        [[rules]]\nexe = \"x.exe\"\n";

    /// A group with apps and a variant: the Groups section above the apps, the group's apps (a
    /// plain string and a table with its conditions), the live check of every app, the settings
    /// and the variant; the app with its own rule says it is also in the group.
    #[test]
    fn a_group_with_apps_and_variants_renders() {
        let mut d = doc(GROUP);
        let windows = vec![
            window(1, "Discord.exe", "Chrome", None, None),
            window(2, "Telegram.exe", "Qt", None, None),
            window(3, "slack.exe", "Chrome_WidgetWin_1", None, None),
            window(4, "slack.exe", "Other", None, None),
        ];
        let live = Live { windows, ..Live::default() };
        let mut state = UiState { rule_app: Some(AppKey::Group(1)), ..UiState::default() };
        let egui_ctx = egui::Context::default();
        theme::install(&egui_ctx);
        // Open the variant and the conditions of the third app.
        for h in ["rules[1].windows[0]", "rules[1].apps[2].class"] {
            state.highlight = Some(KeyPath::parse(h));
            let _ = ts::render_in(&egui_ctx, &mut d, &mut state, &live, page);
        }
        let texts = ts::render_in(&egui_ctx, &mut d, &mut state, &live, page);
        for want in [
            "Apps (2)",
            s::GROUPS,
            "Chat",
            "Tile · Comms · 3 apps · 1 variant",
            "Apps (3)",
            "Telegram.exe",
            "Conditions (1 set)",
            "Window class",
            "Matches 3 open windows",
            "Window variants (1)",
            "Calls: When title contains \"Call\" → Float",
            "What happens with its windows",
            s::NEW_GROUP,
            s::ADD_APP,
        ] {
            assert!(ts::shows(&texts, want), "{want}: {texts:?}");
        }
        assert!(!d.is_dirty(), "rendering changes nothing");
        // The app with a rule of its own.
        state.rule_app = Some(AppKey::Exe("discord.exe".into()));
        let texts = ts::render_in(&egui_ctx, &mut d, &mut state, &live, page);
        assert!(ts::shows(&texts, "Also in group Chat — its own rule wins"), "{texts:?}");
        assert!(ts::shows(&texts, s::SHOW_GROUP));
        assert!(!d.is_dirty(), "rendering changes nothing");
        // An empty group says that it needs an app.
        let mut d = doc("[[rules]]\napps = []\n");
        let texts = ts::render(&mut d, &mut UiState::default(), &Live::default(), page);
        assert!(ts::shows(&texts, "A group needs at least one app: add one below."), "{texts:?}");
        assert!(ts::shows(&texts, "Group 1") && !d.is_dirty(), "{texts:?}");
    }

    /// The menus render (open): "+ New group" with the open windows' and the apps' executables,
    /// "+ Add app" of a group and the "⋯" menu of an app with "Add to group…".
    #[test]
    fn the_group_menus_render() {
        let own: Vec<Value> = doc(GROUP).own_items(&rules_path());
        let apps = app_rules::apps(&own);
        let windows = vec![window(1, "Spotify.exe", "", None, None), window(2, "discord.exe", "", None, None)];
        assert_eq!(group_candidates(&windows, &apps, &[]), ["Spotify.exe", "discord.exe", "x.exe"]);
        let chat = app_rules::members(own[1].as_table().unwrap()).to_vec();
        assert_eq!(group_candidates(&windows, &apps, &chat), ["Spotify.exe", "x.exe"], "not the group's apps");
        let x = apps.iter().find(|a| a.name == "x").unwrap();
        assert_eq!(group_choices(&own, &apps, x), [(1, "Chat".to_owned(), false)]);
        let discord = apps.iter().find(|a| a.name == "Discord").unwrap();
        assert_eq!(group_choices(&own, &apps, discord), [(1, "Chat".to_owned(), true)]);
        // Open each menu by clicking its button and draw it.
        // The app menu's button shows only a symbol: it is found by where it starts.
        for (label, want) in [(Some(s::NEW_GROUP), "Spotify.exe"), (None, s::ADD_TO_GROUP)] {
            let egui_ctx = ts::themed(egui::Theme::Dark);
            let menu_at = std::cell::Cell::new(egui::Pos2::ZERO);
            let draw = |ui: &mut Ui| {
                ui.horizontal(|ui| {
                    let _ = exe_menu(ui, s::NEW_GROUP, "", &group_candidates(&windows, &apps, &[]), None);
                    menu_at.set(ui.cursor().min);
                    let _ = app_menu(ui, &rule_items(2, 3, "Remove app"), &group_choices(&own, &apps, x));
                });
            };
            let out = ts::frame(&egui_ctx, Vec::new(), draw);
            let at = match label {
                Some(label) => {
                    let found = ts::drawn_texts(&out).into_iter().find(|(t, _, _)| t == label);
                    found.map(|(_, _, r)| r.center()).unwrap_or_else(|| panic!("{label} not drawn"))
                }
                None => menu_at.get() + egui::vec2(icons::SIZE_SMALL / 2.0 + 2.0, 6.0),
            };
            for events in ts::click(at) {
                let _ = ts::frame(&egui_ctx, events, draw);
            }
            let out = ts::frame(&egui_ctx, Vec::new(), draw);
            let texts: Vec<String> = ts::drawn_texts(&out).into_iter().map(|(t, _, _)| t).collect();
            assert!(ts::shows(&texts, want), "{label:?}: {texts:?}");
        }
    }

    /// "Make a group" is offered for apps with the same settings and turns them into one group
    /// (one undo step); when it would behave differently, the reason is shown.
    #[test]
    fn making_a_group_from_apps() {
        let text = "[[rules]]\nexe = \"Spotify.exe\"\naction = \"tile\"\nworkspace = \"Media\"\n\
                    [[rules]]\nexe = \"mpv.exe\"\naction = \"tile\"\nworkspace = \"Media\"\n";
        let mut d = doc(text);
        let mut state = UiState { rule_app: Some(AppKey::Exe("spotify.exe".into())), ..UiState::default() };
        let live = Live::default();
        let texts = ts::render(&mut d, &mut state, &live, page);
        assert!(ts::shows(&texts, "Apps with the same settings: mpv") && ts::shows(&texts, s::MAKE_GROUP), "{texts:?}");
        assert!(!d.is_dirty(), "rendering changes nothing");
        let own = d.own_items(&rules_path());
        let group = app_rules::make_group(&own, &[0, 1]).unwrap();
        let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        make_group_now(&mut ctx, &own, &[0, 1], group);
        let rules = ctx.doc.user_value(&rules_path()).and_then(Value::as_array).cloned().unwrap();
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0]["apps"].as_array().map(Vec::len), Some(2));
        assert_eq!(ctx.state.rule_app, Some(AppKey::Group(0)));
        assert!(ctx.doc.undo());
        assert_eq!(ctx.doc.user_value(&rules_path()).and_then(Value::as_array).map(Vec::len), Some(2), "one step");
        // Another rule of the same executable: the reason instead of the button.
        let mut d = doc(&format!("{text}[[rules]]\nexe = \"mpv.exe\"\ntitle = \"x\"\naction = \"float\"\n"));
        let mut state = UiState { rule_app: Some(AppKey::Exe("spotify.exe".into())), ..UiState::default() };
        let texts = ts::render(&mut d, &mut state, &live, page);
        assert!(ts::shows_part(&texts, "may match the same windows"), "{texts:?}");
    }

    /// Adding an app to a group appends its conditions; removing it takes them out again; a new
    /// group starts with one app (each one undo step).
    #[test]
    fn adding_and_removing_apps_of_groups() {
        let mut d = doc(GROUP);
        let mut state = UiState::default();
        let live = Live::default();
        let own = d.own_items(&rules_path());
        let apps = app_rules::apps(&own);
        let x = apps.iter().find(|a| a.name == "x").cloned().unwrap();
        let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        add_to_group(&mut ctx, &own, &apps, &x, 1);
        let ap = KeyPath::parse("rules[1].apps");
        assert_eq!(ctx.doc.user_value(&ap.index(3)), Some(&Value::String("x.exe".into())));
        let own2 = ctx.doc.own_items(&rules_path());
        remove_from_group(&mut ctx, &own2, &apps, &x, 1);
        assert_eq!(ctx.doc.user_value(&ap).and_then(Value::as_array).map(Vec::len), Some(3));
        assert!(ctx.doc.undo());
        assert_eq!(ctx.doc.user_value(&ap).and_then(Value::as_array).map(Vec::len), Some(4));
        // A new group: one app, selected, one undo step.
        let before = ctx.doc.own_items(&rules_path()).len();
        ctx.state.rule_app = None;
        start_group(&mut ctx, "Spotify.exe");
        let rules = ctx.doc.own_items(&rules_path());
        assert_eq!(rules.len(), before + 1);
        assert_eq!(rules[before]["apps"].as_array().cloned(), Some(vec![Value::String("Spotify.exe".into())]));
        assert_eq!(rules[before]["name"].as_str(), Some(s::NEW_GROUP_NAME));
        assert_eq!(ctx.state.rule_app, Some(AppKey::Group(before)));
        assert!(ctx.doc.undo());
        assert_eq!(ctx.doc.own_items(&rules_path()).len(), before);
    }

    /// A plain-string app of a group gets a condition (it becomes a table) and is a plain string
    /// again when only its executable is left.
    #[test]
    fn an_app_of_a_group_becomes_a_table_and_back() {
        let mut d = doc(GROUP);
        let mp = KeyPath::parse("rules[1].apps[1]");
        let mut t = app_rules::member_table(d.user_value(&mp).unwrap());
        t.insert("title".into(), Value::String("Main".into()));
        d.set(&mp, Value::Table(t.clone())).unwrap();
        let back: tessera_core::rules::Rule =
            d.effective_value(&KeyPath::parse("rules[1]")).cloned().unwrap().try_into().unwrap();
        assert!(matches!(back.apps[1], tessera_core::rules::AppMatch::Conditions(_)));
        t.remove("title");
        assert_eq!(app_rules::member_value(t), Value::String("Telegram.exe".into()));
    }

    /// An empty configuration: the empty list with its hint, nothing selected.
    #[test]
    fn an_empty_configuration_renders() {
        let texts = render_rule("");
        assert!(ts::shows(&texts, "Apps (0)"));
        assert!(ts::shows(&texts, "No app rules yet. Add an app to give its windows a fixed place."), "{texts:?}");
        assert!(ts::shows(&texts, "Select an app on the left, or add one."));
    }

    /// A jump to a condition of a window variant (search, problems list) selects its app, opens the
    /// variant's card and reaches the field.
    #[test]
    fn a_jump_to_a_variant_selects_its_app() {
        let mut d = doc(OBSIDIAN);
        let mut state = UiState {
            rule_app: Some(AppKey::Exe("chrome.exe".into())),
            rule_filter: "chrome".into(),
            highlight: Some(KeyPath::parse("rules[0].windows[1].class")),
            ..UiState::default()
        };
        let texts = ts::render(&mut d, &mut state, &Live::default(), page);
        assert_eq!(state.rule_app, Some(AppKey::Exe("obsidian.exe".into())));
        assert!(state.highlight.is_none(), "the field was reached");
        assert!(state.rule_filter.is_empty(), "the search does not hide it");
        assert!(ts::shows(&texts, "Window class"), "{texts:?}");
        // A jump to an "Other window rule".
        let mut d =
            doc("[[rules]]\nexe = \"a.exe\"\n[[rules]]\nclass = \"OperationStatusWindow\"\naction = \"float\"\n");
        let mut state = UiState { highlight: Some(KeyPath::parse("rules[1]")), ..UiState::default() };
        let texts = ts::render(&mut d, &mut state, &Live::default(), page);
        assert_eq!(state.rule_app, Some(AppKey::Rule(1)));
        assert!(
            ts::shows(&texts, "Other window rules") && ts::shows(&texts, "class OperationStatusWindow"),
            "{texts:?}"
        );
    }
}
