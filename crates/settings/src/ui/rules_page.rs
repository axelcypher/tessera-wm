//! App rules: create rules from the windows that are open right now, edit, reorder
//! and test them against the open windows; the community rules below them.

use eframe::egui::{self, RichText, Ui};
use tessera_config::community::{CommunityStatus, format_time, relative_time};
use toml::{Table, Value};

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
    let workspaces = rules::workspace_names(ctx.doc.effective(), ctx.live.snapshot.as_ref());
    let monitors = rules::monitor_choices(ctx.doc.effective(), ctx.live.snapshot.as_ref());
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
        let shown = draft
            .monitor
            .as_ref()
            .and_then(|m| monitors.iter().find(|(v, _)| v == m).map(|(_, l)| l.clone()))
            .unwrap_or_else(|| "any".to_owned());
        egui::ComboBox::from_id_salt("draft-monitor").selected_text(shown).show_ui(ui, |ui| {
            ui.selectable_value(&mut draft.monitor, None, "any");
            for (v, label) in &monitors {
                ui.selectable_value(&mut draft.monitor, Some(v.clone()), label);
            }
        });
        ui.end_row();
        ui.label("Workspace");
        let shown = draft.workspace.as_ref().map_or_else(|| "any".to_owned(), value::display_short);
        egui::ComboBox::from_id_salt("draft-workspace").selected_text(shown).show_ui(ui, |ui| {
            ui.selectable_value(&mut draft.workspace, None, "any");
            for name in &workspaces {
                let here = window.workspace.as_deref() == Some(name.as_str());
                let label = if here { format!("{name} (where it is now)") } else { name.clone() };
                ui.selectable_value(&mut draft.workspace, Some(Value::String(name.clone())), label);
            }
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
    stack_group(ui, ctx, p);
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

/// The stack group of the rule at `p`: a text field and a choice of the groups the rules use.
fn stack_group(ui: &mut Ui, ctx: &mut Ctx<'_>, p: &KeyPath) {
    let kp = p.key("stack");
    let description = ctx.doc.schema_arc().node_at(&kp, None).and_then(|n| n.description().map(str::to_owned));
    let groups = rules::stack_groups(ctx.doc.effective());
    widgets::grid(ui, (p, "stack"), |ui| {
        widgets::row_with_help(
            ui,
            ctx,
            &kp,
            s::STACK_GROUP,
            Some(s::STACK_GROUP_HELP),
            description.as_deref(),
            |ui, ctx| {
                let current = ctx.value(&kp).and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
                let mut text = current.clone();
                let resp = ui.add(egui::TextEdit::singleline(&mut text).hint_text("none").desired_width(160.0));
                if resp.changed() {
                    type_stack_group(ctx, &kp, &text);
                }
                if resp.lost_focus() {
                    ctx.doc.end_edit();
                }
                let others = other_stack_groups(groups, &current);
                if !others.is_empty() {
                    egui::ComboBox::from_id_salt((&kp, "groups"))
                        .selected_text(s::STACK_GROUPS_IN_USE)
                        .width(130.0)
                        .show_ui(ui, |ui| {
                            for g in others {
                                if ui.selectable_label(false, &g).clicked() {
                                    choose_stack_group(ctx, &kp, g);
                                }
                            }
                        });
                }
            },
        );
    });
}

/// The text of the stack group field changed: store it, or remove the key for an empty or blank
/// text. Typing is one undo step until the field loses the focus.
fn type_stack_group(ctx: &mut Ctx<'_>, kp: &KeyPath, text: &str) {
    match rules::stack_value(text) {
        Some(v) => ctx.set(kp, v),
        None => ctx.reset(kp),
    }
}

/// A group chosen from "Groups in use" (one undo step of its own).
fn choose_stack_group(ctx: &mut Ctx<'_>, kp: &KeyPath, group: String) {
    ctx.doc.end_edit();
    ctx.set(kp, Value::String(group));
    ctx.doc.end_edit();
}

/// The groups offered for a rule whose group is `current`: the other groups in use (names
/// ignore the case of ASCII letters, like in Tessera).
fn other_stack_groups(groups: Vec<String>, current: &str) -> Vec<String> {
    groups.into_iter().filter(|g| !g.eq_ignore_ascii_case(current.trim())).collect()
}

/// Editor of a window condition: operator, text, "not" and case sensitivity. Lists of
/// conditions are edited as TOML text.
pub(crate) fn matcher_editor(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, current: Option<&Value>) {
    let simple = current.map(rules::simple_matcher);
    if let Some(None) = simple {
        widgets::edit_inline_toml(ui, ctx, path, current);
        return;
    }
    let m = simple.flatten();
    let shown = m.as_ref().map_or("any", |m| m.op.label());
    let mut chosen: Option<Option<MatchOp>> = None;
    egui::ComboBox::from_id_salt((path, "op")).selected_text(shown).width(110.0).show_ui(ui, |ui| {
        if ui.selectable_label(m.is_none(), "any").clicked() {
            chosen = Some(None);
        }
        for op in MatchOp::ALL {
            if ui.selectable_label(m.as_ref().is_some_and(|m| m.op == op), op.label()).clicked() {
                chosen = Some(Some(op));
            }
        }
    });
    match chosen {
        Some(None) => ctx.reset(path),
        Some(Some(op)) => {
            let mut new =
                m.clone().unwrap_or(SimpleMatcher { op, text: String::new(), negate: false, case_sensitive: false });
            new.op = op;
            ctx.set(path, rules::matcher_value(&new));
        }
        None => {}
    }
    let Some(mut m) = m else { return };
    let before = m.clone();
    let resp = ui.add(egui::TextEdit::singleline(&mut m.text).desired_width(200.0));
    ui.toggle_value(&mut m.negate, "not").on_hover_text("Invert the condition");
    ui.toggle_value(&mut m.case_sensitive, "Aa").on_hover_text("Case-sensitive");
    if m != before {
        ctx.set(path, rules::matcher_value(&m));
    }
    if resp.lost_focus() {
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

    /// Typing a group, clearing the field (the key is removed, no blank group is written),
    /// choosing a group in use, and undo: typing is one step, clearing and choosing one each.
    #[test]
    fn editing_the_stack_group() {
        let mut d = doc("[[rules]]\nexe = \"Discord.exe\"\nstack = \"chat\"\n[[rules]]\nexe = \"Telegram.exe\"\n");
        let mut state = UiState::default();
        let live = Live::default();
        let kp = KeyPath::parse("rules[1].stack");
        let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        for text in ["m", "me", "media"] {
            type_stack_group(&mut ctx, &kp, text);
        }
        ctx.doc.end_edit();
        assert_eq!(ctx.doc.user_value(&kp).and_then(Value::as_str), Some("media"));
        type_stack_group(&mut ctx, &kp, " ");
        ctx.doc.end_edit();
        assert!(ctx.doc.user_value(&kp).is_none(), "a blank field removes the key");
        let offered = other_stack_groups(rules::stack_groups(ctx.doc.effective()), "");
        assert_eq!(offered, ["chat"]);
        assert!(other_stack_groups(vec!["chat".into()], " CHAT ").is_empty(), "the rule's own group is not offered");
        choose_stack_group(&mut ctx, &kp, "chat".into());
        assert_eq!(ctx.doc.user_value(&kp).and_then(Value::as_str), Some("chat"));
        assert!(d.undo());
        assert!(d.user_value(&kp).is_none(), "undo the choice");
        assert!(d.undo());
        assert_eq!(d.user_value(&kp).and_then(Value::as_str), Some("media"), "undo the clearing");
        assert!(d.undo());
        assert!(d.user_value(&kp).is_none(), "typing was one step");
        assert!(!d.is_dirty());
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
