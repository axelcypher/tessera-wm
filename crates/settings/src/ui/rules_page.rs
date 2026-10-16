//! App rules: create rules from the windows that are open right now, edit, reorder
//! and test them against the open windows; the community rules below them.

use eframe::egui::{self, RichText, Ui};
use tessera_config::community::{CommunityStatus, format_time, relative_time};
use toml::{Table, Value};

use crate::choices::{self, Source};
use crate::community::{Exclusion, exclude_positions};
use crate::keypath::KeyPath;
use crate::rules::{self, MatchBy, MatchOp, RuleDraft, SimpleMatcher};
use crate::strings as s;
use crate::value;
use crate::worker::Job;

use super::generic;
use super::widgets::{self, Action, Ctx, MenuItem, NoticeKind};

fn rules_path() -> KeyPath {
    KeyPath::parse("rules")
}

pub(crate) fn page(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    widgets::page_title(
        ui,
        s::PAGE_RULES,
        Some(
            "Rules give applications a fixed place (monitor, workspace, position) or change how they are managed. \
             All matching rules apply in order: later rules override earlier ones, except that \"ignore\" always wins.",
        ),
    );
    builder(ui, ctx);
    ui.separator();
    list(ui, ctx);
    ui.separator();
    community(ui, ctx);
}

fn community_path() -> KeyPath {
    KeyPath::parse("community_rules")
}

/// The community rules: switch, status with "Update now", download settings and the searchable,
/// read-only list whose entries can be excluded.
fn community(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let path = community_path();
    widgets::section_title_at(
        ui,
        Some((ctx, &path)),
        "Community rules",
        Some(
            "komorebi's community-maintained rules for applications with unusual windows. Tessera downloads them \
             regularly and applies them below your rules: your rules always win.",
        ),
    );
    generic::fields(ui, ctx, &path, &["enabled"]);
    community_status(ui, ctx);
    egui::CollapsingHeader::new("Download settings and exclusions").id_salt("community-settings").show(ui, |ui| {
        generic::fields(ui, ctx, &path, &["interval_hours", "url", "exclude"]);
    });
    community_list(ui, ctx);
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
                .color(widgets::ERROR),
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
            .color(widgets::WARNING),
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

fn community_list(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let Some(list) = &ctx.live.community_list else {
        let text =
            ctx.live.community_list_error.as_deref().unwrap_or(
                "No community rules have been downloaded yet. Tessera downloads them shortly after it starts.",
            );
        widgets::hint(ui, text);
        return;
    };
    // A cache of another address is not in use (the daemon downloads the configured one).
    let url = ctx
        .doc
        .effective_value(&community_path().key("url"))
        .and_then(Value::as_str)
        .unwrap_or(tessera_config::community::DEFAULT_URL);
    if list.source != url {
        widgets::hint(
            ui,
            &format!(
                "The cached community rules come from {}, not from the configured address; they are not in use. \
                 Tessera downloads the configured file shortly after you save.",
                list.source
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
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let title = format!("Community entries ({} applications, {} rules)", list.entries.len(), list.rule_count());
        ui.label(RichText::new(title).strong());
        ui.add(egui::TextEdit::singleline(&mut ctx.state.community_filter).hint_text("search").desired_width(180.0));
    });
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
                            text = text.color(widgets::WARNING);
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

fn builder(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    egui::CollapsingHeader::new(RichText::new("Create a rule from an open window").strong())
        .id_salt("rule-builder")
        .default_open(true)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.button(s::REFRESH).on_hover_text("Ask Tessera for the open windows").clicked() {
                    ctx.act(Action::Job(Job::FetchState));
                }
                if ctx.live.snapshot_pending {
                    ui.spinner();
                }
                ui.add(egui::TextEdit::singleline(&mut ctx.state.rule_filter).hint_text("filter").desired_width(180.0));
            });
            if ctx.live.windows.is_empty() {
                widgets::hint(ui, ctx.live.snapshot_error.as_deref().unwrap_or(s::NEEDS_DAEMON));
                return;
            }
            let filter = ctx.state.rule_filter.to_lowercase();
            egui::ScrollArea::vertical().id_salt("windows").max_height(170.0).show(ui, |ui| {
                egui::Grid::new("windows-grid").striped(true).num_columns(4).spacing([12.0, 2.0]).show(ui, |ui| {
                    for h in ["Executable", "Class", "Title", "Where"] {
                        ui.label(RichText::new(h).weak());
                    }
                    ui.end_row();
                    for w in &ctx.live.windows {
                        let text = format!("{} {} {}", w.exe, w.class, w.title).to_lowercase();
                        if !filter.is_empty() && !text.contains(&filter) {
                            continue;
                        }
                        let selected = ctx.state.rule_window == Some(w.id);
                        if ui.selectable_label(selected, &w.exe).clicked() {
                            ctx.state.rule_window = Some(w.id);
                            ctx.state.rule_draft = Some(RuleDraft::for_window(w));
                        }
                        ui.label(RichText::new(&w.class).monospace().small());
                        let title: String = w.title.chars().take(60).collect();
                        ui.label(title);
                        ui.label(RichText::new(&w.location).weak());
                        ui.end_row();
                    }
                });
            });
            let Some(id) = ctx.state.rule_window else {
                widgets::hint(ui, "Select a window to create a rule for it.");
                return;
            };
            let Some(window) = ctx.live.windows.iter().find(|w| w.id == id).cloned() else {
                widgets::hint(ui, "The selected window was closed; select another one.");
                return;
            };
            let Some(mut draft) = ctx.state.rule_draft.clone() else { return };
            draft_form(ui, ctx, &window, &mut draft);
            let table = draft.to_table(&window);
            ui.horizontal(|ui| {
                ui.label(RichText::new(value::to_inline(&Value::Table(table.clone()))).monospace());
            });
            match rules::matching_windows(&table, &ctx.live.windows) {
                Ok(m) => widgets::hint(ui, &format!("Matches {} of the open windows.", m.len())),
                Err(e) => {
                    ui.label(RichText::new(e).color(widgets::ERROR));
                }
            }
            if ui.button(format!("{} rule", s::ADD)).clicked() {
                let len = ctx.doc.own_items(&rules_path()).len();
                ctx.insert(&rules_path(), len, Value::Table(table));
                ctx.act(Action::Notice(
                    NoticeKind::Success,
                    format!("Rule for {} added at the end of the list.", window.exe),
                ));
                ctx.state.rule_window = None;
                ctx.state.rule_draft = None;
                return;
            }
            ctx.state.rule_draft = Some(draft);
        });
}

fn draft_form(ui: &mut Ui, ctx: &mut Ctx<'_>, window: &rules::OpenWindow, draft: &mut RuleDraft) {
    // The same values as the monitor and workspace of a rule in the list (nothing made up).
    let rule = KeyPath::parse("rules[0]");
    let workspaces = choices::choices(Source::Workspaces, &rule.key("workspace"), &ctx.known());
    let monitors = choices::choices(Source::Monitors, &rule.key("monitor"), &ctx.known());
    let schema = ctx.doc.schema_arc();
    let actions: Vec<String> = schema
        .node_at(&KeyPath::parse("rules[0].action"), None)
        .map(|n| generic::enum_options(ctx, n).into_iter().map(|(v, _)| v).collect())
        .unwrap_or_default();
    egui::Grid::new("rule-draft").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
        ui.label("Match");
        egui::ComboBox::from_id_salt("draft-match").selected_text(draft.match_by.label()).show_ui(ui, |ui| {
            for m in MatchBy::ALL {
                ui.selectable_value(&mut draft.match_by, m, m.label());
            }
        });
        ui.end_row();
        if draft.match_by == MatchBy::ExeAndTitle {
            ui.label("Title contains");
            ui.text_edit_singleline(&mut draft.title);
            ui.end_row();
        }
        ui.label("Action");
        let shown = draft.action.clone().unwrap_or_else(|| s::DEFAULT_SUFFIX.to_owned());
        egui::ComboBox::from_id_salt("draft-action").selected_text(shown).show_ui(ui, |ui| {
            ui.selectable_value(&mut draft.action, None, s::DEFAULT_SUFFIX);
            for a in &actions {
                ui.selectable_value(&mut draft.action, Some(a.clone()), a);
            }
        });
        ui.end_row();
        ui.label("Monitor");
        ui.horizontal(|ui| {
            let shown = draft
                .monitor
                .as_ref()
                .map(|m| monitors.find(m).map_or_else(|| value::display_short(m), |c| c.label.clone()))
                .unwrap_or_else(|| "any".to_owned());
            egui::ComboBox::from_id_salt("draft-monitor").selected_text(shown).show_ui(ui, |ui| {
                ui.selectable_value(&mut draft.monitor, None, "any");
                for c in &monitors.items {
                    let here = c.value.as_integer().and_then(|i| usize::try_from(i).ok()) == window.monitor;
                    let label = if here { format!("{} (where it is now)", c.label) } else { c.label.clone() };
                    ui.selectable_value(&mut draft.monitor, Some(c.value.clone()), label);
                }
            });
            note(ui, &monitors);
        });
        ui.end_row();
        ui.label("Workspace");
        ui.horizontal(|ui| {
            let shown = draft.workspace.as_ref().map_or_else(|| "any".to_owned(), value::display_short);
            egui::ComboBox::from_id_salt("draft-workspace").selected_text(shown).show_ui(ui, |ui| {
                ui.selectable_value(&mut draft.workspace, None, "any");
                for c in &workspaces.items {
                    let here = window.workspace.as_deref() == c.value.as_str();
                    let label = if here { format!("{} (where it is now)", c.label) } else { c.label.clone() };
                    ui.selectable_value(&mut draft.workspace, Some(c.value.clone()), label);
                }
            });
            note(ui, &workspaces);
        });
        ui.end_row();
        ui.label("");
        ui.checkbox(&mut draft.enforce_always, "Move it back whenever it shows up elsewhere (enforce = \"always\")");
        ui.end_row();
        ui.label("");
        ui.checkbox(&mut draft.follow, "Switch to the workspace when the window opens (follow)");
        ui.end_row();
        ui.label("Name (optional)");
        ui.text_edit_singleline(&mut draft.name);
        ui.end_row();
    });
}

/// Where the values of a choice come from, or why there are none (ⓘ with a tooltip).
fn note(ui: &mut Ui, c: &choices::Choices) {
    if let Some(n) = &c.note {
        ui.label(RichText::new("ⓘ").weak()).on_hover_text(n);
    }
}

fn list(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let path = rules_path();
    let own = ctx.doc.own_items(&path);
    let len = own.len();
    let locked = ctx.locked(&path);
    ui.horizontal(|ui| {
        let resp = ui.label(RichText::new(format!("Rules ({len})")).strong().size(widgets::SECTION_SIZE));
        ctx.take_highlight(&path, &resp);
        widgets::status(ui, ctx, &path);
    });
    widgets::hint(ui, "Open a rule to edit it; its menu button moves, duplicates or removes it.");
    for (i, rule) in own.iter().enumerate() {
        let p = path.index(i);
        let summary = rule.as_table().map(rules::summary).unwrap_or_default();
        let mut title = RichText::new(format!("{}. {summary}", i + 1));
        if let Some(sev) = ctx.doc.worst_under(&p) {
            title =
                title.color(if sev == crate::validation::Severity::Error { widgets::ERROR } else { widgets::WARNING });
        }
        let action = generic::collapsing_with_menu(
            ui,
            ctx,
            &p,
            title,
            false,
            |ui, _| ui.add_enabled_ui(!locked, |ui| widgets::menu(ui, &rule_items(i, len))).inner,
            |ui, ctx| {
                ui.add_enabled_ui(!locked, |ui| rule_editor(ui, ctx, &p));
            },
        );
        match action {
            Some(RuleAction::Element(op)) => widgets::apply_element_op(ctx, &path, i, op),
            Some(RuleAction::Duplicate) => ctx.insert(&path, i + 1, rule.clone()),
            None => {}
        }
    }
    ui.add_enabled_ui(!locked, |ui| {
        if ui.button(format!("{} empty rule", s::ADD)).clicked() {
            let mut t = Table::new();
            t.insert("exe".into(), Value::String("app.exe".into()));
            ctx.insert(&path, len, Value::Table(t));
        }
    });
    widgets::appended_note(ui, ctx, &path, |v| v.as_table().map(rules::summary).unwrap_or_default());
}

/// An action of the "⋯" menu of a rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RuleAction {
    Element(widgets::ElementOp),
    Duplicate,
}

/// The "⋯" menu of the rule `index` of `len`: move up, move down, duplicate, remove.
pub(crate) fn rule_items(index: usize, len: usize) -> Vec<MenuItem<RuleAction>> {
    let mut items: Vec<MenuItem<RuleAction>> = widgets::element_items(index, len, "Remove rule")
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
    items.insert(at, MenuItem::new(RuleAction::Duplicate, s::DUPLICATE).hint("Add a copy below this rule"));
    items
}

fn rule_editor(ui: &mut Ui, ctx: &mut Ctx<'_>, p: &KeyPath) {
    widgets::problem_icon(ui, ctx, p);
    generic::fields(ui, ctx, p, &["name"]);
    widgets::grid(ui, (p, "matchers"), |ui| {
        for (key, text) in
            [("exe", "Executable"), ("class", "Window class"), ("title", "Title"), ("path", "Executable path")]
        {
            let kp = p.key(key);
            let description = ctx.doc.schema_arc().node_at(&kp, None).and_then(|n| n.description().map(str::to_owned));
            widgets::row(ui, ctx, &kp, text, description.as_deref(), |ui, ctx| {
                let current = ctx.value(&kp);
                matcher_editor(ui, ctx, &kp, current.as_ref());
            });
        }
    });
    generic::section(ui, ctx, p, &["name", "exe", "class", "title", "path", "stack"]);
    // The stack group: a choice of the groups in use, or another name ("Other value…").
    generic::fields(ui, ctx, p, &["stack"]);
    if let Some(rule) = ctx.doc.effective_value(p).and_then(Value::as_table).cloned() {
        match rules::matching_windows(&rule, &ctx.live.windows) {
            Ok(m) if ctx.live.windows.is_empty() => {
                let _ = m;
                widgets::hint(ui, "Refresh the window list above to see which open windows this rule matches.");
            }
            Ok(m) => {
                let names: Vec<String> = m
                    .iter()
                    .filter_map(|i| ctx.live.windows.get(*i))
                    .map(|w| format!("{} \"{}\"", w.exe, w.title))
                    .collect();
                let text = if names.is_empty() {
                    "Matches none of the open windows.".to_owned()
                } else {
                    format!("Matches {} open window(s): {}", names.len(), names.join(", "))
                };
                widgets::hint(ui, &text);
            }
            Err(e) => {
                ui.label(RichText::new(e).color(widgets::ERROR));
            }
        }
        // Windows of the rule that a community `ignore` keeps ignored (as Tessera reports it for
        // the saved rules; the ignored windows are not in the window list).
        let uncovered = ctx.live.community.as_ref().map(|s| s.uncovered.as_slice()).unwrap_or_default();
        for u in rules::uncovered_for(&rule, uncovered) {
            ui.label(RichText::new(uncovered_text(u)).color(widgets::WARNING));
        }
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
/// executable and the class), "not" and case sensitivity. Several conditions that must all match
/// are a list of such rows; conditions that are nested deeper are edited as TOML text.
pub(crate) fn matcher_editor(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, current: Option<&Value>) {
    let key = path.last_key().map(str::to_owned);
    let source = condition_source(key.as_deref());
    match current {
        Some(Value::Array(items)) => {
            let simple: Option<Vec<SimpleMatcher>> = items.iter().map(rules::simple_matcher).collect();
            match simple {
                Some(list) if !list.is_empty() => condition_list(ui, ctx, path, &list, source),
                _ => widgets::edit_inline_toml(ui, ctx, path, current),
            }
        }
        Some(v) if rules::simple_matcher(v).is_none() => widgets::edit_inline_toml(ui, ctx, path, current),
        _ => {
            let m = current.and_then(rules::simple_matcher);
            ui.horizontal(|ui| {
                condition_row(ui, ctx, path, m.as_ref(), source, true);
                if let Some(v) = current
                    && ui.small_button("➕").on_hover_text(s::ADD_CONDITION_HINT).clicked()
                {
                    ctx.set(path, Value::Array(vec![v.clone(), Value::String(String::new())]));
                }
            });
        }
    }
}

/// Conditions that must all match: one row each with a "⋯" menu (move, remove) and a button
/// that adds another one.
fn condition_list(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, list: &[SimpleMatcher], source: Option<Source>) {
    let len = list.len();
    ui.vertical(|ui| {
        for (i, m) in list.iter().enumerate() {
            let p = path.index(i);
            ui.horizontal(|ui| {
                condition_row(ui, ctx, &p, Some(m), source, false);
                widgets::problem_icon(ui, ctx, &p);
                if let Some(op) = widgets::menu(ui, &widgets::element_items(i, len, "Remove this condition")) {
                    if op == widgets::ElementOp::Remove && len == 2 {
                        // Back to a single condition.
                        ctx.set(path, rules::matcher_value(&list[1 - i]));
                    } else {
                        widgets::apply_element_op(ctx, path, i, op);
                    }
                }
            });
        }
        ui.horizontal(|ui| {
            if ui.small_button(s::ADD).on_hover_text(s::ADD_CONDITION_HINT).clicked() {
                ctx.insert(path, len, Value::String(String::new()));
            }
            widgets::hint(ui, "All conditions must match.");
        });
    });
}

/// One condition at `path`: operator ("any" removes it, where offered), text, the values of
/// `source`, "not" and case sensitivity.
fn condition_row(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    path: &KeyPath,
    m: Option<&SimpleMatcher>,
    source: Option<Source>,
    any: bool,
) {
    let shown = m.map_or("any", |m| m.op.label());
    let mut chosen: Option<Option<MatchOp>> = None;
    egui::ComboBox::from_id_salt((path, "op")).selected_text(shown).width(110.0).show_ui(ui, |ui| {
        if any && ui.selectable_label(m.is_none(), "any").clicked() {
            chosen = Some(None);
        }
        for op in MatchOp::ALL {
            if ui.selectable_label(m.is_some_and(|m| m.op == op), op.label()).clicked() {
                chosen = Some(Some(op));
            }
        }
    });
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
    let resp = edited.as_mut().map(|e| ui.add(egui::TextEdit::singleline(&mut e.text).desired_width(200.0)));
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

    use std::sync::Arc;

    use tessera_config::community::{CACHE_VERSION, Cache, DEFAULT_URL};

    use super::*;
    use crate::backend::config::{Layers, schema_json};
    use crate::backend::ipc::DaemonStatus;
    use crate::community::CommunityList;
    use crate::document::Document;
    use crate::schema::Schema;
    use crate::storage::{DiskState, Fingerprint};
    use crate::ui::widgets::{Live, UiState};

    fn doc(text: &str) -> Document {
        let disk = DiskState {
            path: "tessera.toml".into(),
            text: text.to_owned(),
            bom: false,
            fingerprint: Fingerprint::of(text.as_bytes()),
        };
        Document::open(disk, Arc::new(Schema::new(schema_json())), Arc::new(Layers::builtin_only()))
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
            let mut d = doc("[community_rules]\nexclude = [\"Steam\"]\n");
            let mut state = UiState { community_filter: "s".into(), ..UiState::default() };
            let live = Live { status: daemon, community, community_list: list, ..Live::default() };
            let egui_ctx = egui::Context::default();
            let _ = egui_ctx.run(egui::RawInput::default(), |c| {
                egui::CentralPanel::default().show(c, |ui| {
                    let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
                    page(ui, &mut ctx);
                });
            });
            assert!(!d.is_dirty(), "rendering changes nothing");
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
        let egui_ctx = egui::Context::default();
        for i in 0..4 {
            let _ = egui_ctx.run(egui::RawInput::default(), |c| {
                egui::CentralPanel::default().show(c, |ui| {
                    let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
                    rule_editor(ui, &mut ctx, &KeyPath::parse(&format!("rules[{i}]")));
                });
            });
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
        let mut state = UiState::default();
        state.custom_values.insert(kp.clone());
        let live = Live::default();
        let egui_ctx = egui::Context::default();
        let _ = egui_ctx.run(egui::RawInput::default(), |c| {
            egui::CentralPanel::default().show(c, |ui| {
                let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
                rule_editor(ui, &mut ctx, &KeyPath::parse("rules[1]"));
            });
        });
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

    /// B9: the form for a rule from an open window offers the monitors and workspaces Tessera
    /// knows, without made-up monitors when the window manager reports none.
    #[test]
    fn the_rule_builder_offers_only_known_monitors() {
        let windows = vec![window(1, "firefox.exe", "MozillaWindowClass", Some(0), Some("web"))];
        let text = "[[monitors]]\nname = \"side\"\n[general]\ndefault_workspaces = [\"1\", \"web\"]\n";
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
            let draft = RuleDraft::for_window(&windows[0]);
            let mut state = UiState { rule_window: Some(1), rule_draft: Some(draft), ..UiState::default() };
            let egui_ctx = egui::Context::default();
            let _ = egui_ctx.run(egui::RawInput::default(), |c| {
                egui::CentralPanel::default().show(c, |ui| {
                    let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
                    let offered = choices::choices(Source::Monitors, &at, &ctx.known());
                    let values: Vec<Value> = offered.items.iter().map(|c| c.value.clone()).collect();
                    assert_eq!(values, [Value::String("side".into())], "only the configured name");
                    page(ui, &mut ctx);
                });
            });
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
        let egui_ctx = egui::Context::default();
        for i in 0..2 {
            let _ = egui_ctx.run(egui::RawInput::default(), |c| {
                egui::CentralPanel::default().show(c, |ui| {
                    let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
                    rule_editor(ui, &mut ctx, &KeyPath::parse(&format!("rules[{i}]")));
                });
            });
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
}
