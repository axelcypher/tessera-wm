//! The generic editor: renders any part of the configuration from the JSON schema, so every key
//! is editable even without a dedicated page (including keys added in future versions).
//!
//! Simple values (booleans, numbers, text, choices, colours, lengths, commands, optional values
//! and lists of simple values) become rows of a grid; tables, maps and lists of tables become
//! collapsible sections. Anything else is edited as inline TOML text.

use eframe::egui::{self, RichText, Ui};
use toml::Value;

use crate::keypath::{KeyPath, Seg};
use crate::schema::{Kind, Node};
use crate::strings::{self as s, humanize};
use crate::value;

use super::widgets::{self, Ctx};

/// Whether a node is rendered as one grid row.
fn is_simple(node: Node<'_>) -> bool {
    if matches!(node.type_name(), Some("Color" | "Length" | "Command" | "Actions" | "Binding" | "Matcher")) {
        return true;
    }
    match node.kind() {
        Kind::Bool | Kind::Integer { .. } | Kind::Number { .. } | Kind::String | Kind::Enum { .. } | Kind::Any => true,
        Kind::Optional(inner) => is_simple(inner),
        // Lists are blocks of their own: a multi-line cell would stretch the grid rows.
        Kind::Array(_) => false,
        Kind::Union(alts) => {
            alts.iter().all(|a| !matches!(a.kind(), Kind::Object { .. })) || node.type_name().is_some()
        }
        Kind::Object { .. } => false,
    }
}

/// The label of the last path segment: the label of [`s::SETTINGS`], or the humanized key.
pub(crate) fn label_of(path: &KeyPath) -> String {
    if let Some((label, _)) = s::setting_text(&path.to_string()) {
        return label.to_owned();
    }
    match path.last() {
        Some(Seg::Key(k)) => humanize(k),
        Some(Seg::Index(i)) => format!("#{}", i + 1),
        None => String::new(),
    }
}

/// The short help line of a setting ([`s::SETTINGS`]).
fn help_of(path: &KeyPath) -> Option<&'static str> {
    s::setting_text(&path.to_string()).map(|(_, help)| help)
}

/// All fields of the table at `path`, except `skip`.
pub(crate) fn section(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, skip: &[&str]) {
    let schema = ctx.doc.schema_arc();
    let Some(node) = schema.node_at(path, Some(ctx.doc.user())) else {
        widgets::hint(ui, &format!("'{path}' is not part of the configuration schema"));
        return;
    };
    let Kind::Object { fields, extra, .. } = node.non_null().kind() else {
        field(ui, ctx, path);
        return;
    };
    let names: Vec<&str> = fields.iter().map(|(n, _)| *n).filter(|n| !skip.contains(n)).collect();
    let order = ctx.doc.field_order(path, &names);
    let nodes: Vec<(KeyPath, Node<'_>)> = order
        .iter()
        .filter_map(|n| fields.iter().find(|(f, _)| f == n).map(|(_, node)| (path.key(n.clone()), *node)))
        .collect();
    render_fields(ui, ctx, path, &nodes);
    if let Some(extra) = extra {
        map_entries(ui, ctx, path, extra, &names);
    }
}

/// The keys [`section`] shows for the table at `path` with `skip` (fixed fields only).
pub(crate) fn section_keys(ctx: &Ctx<'_>, path: &KeyPath, skip: &[&str]) -> Vec<String> {
    let schema = ctx.doc.schema_arc();
    let Some(Kind::Object { fields, .. }) = schema.node_at(path, Some(ctx.doc.user())).map(|n| n.non_null().kind())
    else {
        return Vec::new();
    };
    let names: Vec<&str> = fields.iter().map(|(n, _)| *n).filter(|n| !skip.contains(n)).collect();
    ctx.doc.field_order(path, &names)
}

/// Only the listed keys of the table at `path`, in this order.
pub(crate) fn fields(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, keys: &[&str]) {
    let schema = ctx.doc.schema_arc();
    let nodes: Vec<(KeyPath, Node<'_>)> = keys
        .iter()
        .filter_map(|k| {
            let p = path.key(*k);
            schema.node_at(&p, Some(ctx.doc.user())).map(|n| (p, n))
        })
        .collect();
    render_fields(ui, ctx, path, &nodes);
}

/// One value with its label (a grid row for simple values, a section otherwise).
pub(crate) fn field(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath) {
    let schema = ctx.doc.schema_arc();
    if let Some(node) = schema.node_at(path, Some(ctx.doc.user())) {
        let parent = path.parent().unwrap_or_default();
        render_fields(ui, ctx, &parent, &[(path.clone(), node)]);
    }
}

fn render_fields(ui: &mut Ui, ctx: &mut Ctx<'_>, parent: &KeyPath, nodes: &[(KeyPath, Node<'_>)]) {
    let mut pending: Vec<&(KeyPath, Node<'_>)> = Vec::new();
    let flush = |ui: &mut Ui, ctx: &mut Ctx<'_>, pending: &mut Vec<&(KeyPath, Node<'_>)>| {
        let Some(first) = pending.first() else { return };
        // Every field is shown once per page, so the first field identifies the grid.
        widgets::grid(ui, (parent, &first.0, "fields"), |ui| {
            for (path, node) in pending.iter() {
                let text = label_of(path);
                let description = node.description().map(str::to_owned);
                widgets::row_with_help(ui, ctx, path, &text, help_of(path), description.as_deref(), |ui, ctx| {
                    simple_editor(ui, ctx, path, *node);
                });
            }
        });
        pending.clear();
    };
    for entry in nodes {
        if is_simple(entry.1) {
            pending.push(entry);
        } else {
            flush(ui, ctx, &mut pending);
            compound(ui, ctx, &entry.0, entry.1);
        }
    }
    flush(ui, ctx, &mut pending);
}

/// Options of an enumeration, including custom layouts for layout fields.
pub(crate) fn enum_options(ctx: &Ctx<'_>, node: Node<'_>) -> Vec<(String, Option<String>)> {
    let Kind::Enum { options, open } = node.non_null().kind() else { return Vec::new() };
    let mut out: Vec<(String, Option<String>)> =
        options.iter().map(|o| (o.value.to_owned(), o.description.map(str::to_owned))).collect();
    if open.is_some_and(|p| p.contains("custom:")) {
        for name in ctx.doc.effective().get("layouts").and_then(Value::as_table).into_iter().flatten().map(|(k, _)| k) {
            out.push((format!("custom:{name}"), Some("Custom layout from [layouts]".to_owned())));
        }
    }
    out
}

/// The editor of a simple value (one grid cell).
pub(crate) fn simple_editor(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, node: Node<'_>) {
    // Values inside list elements (e.g. a rule's `enforce`) have no layer below them: an unset
    // value shows the schema default (nothing is written until it is changed).
    let current = ctx.value(path).or_else(|| node.default().and_then(value::from_json));
    ui.horizontal(|ui| match node.type_name() {
        Some("Color") => widgets::edit_color(ui, ctx, path, current.as_ref()),
        Some("Length") => widgets::edit_length(ui, ctx, path, current.as_ref()),
        Some("Command") => {
            let text = current.as_ref().and_then(Value::as_str).unwrap_or_default().to_owned();
            widgets::edit_command(ui, ctx, path, &text, 260.0);
        }
        Some("Actions" | "Binding") if current.as_ref().is_none_or(|v| !v.is_table()) => {
            actions_editor(ui, ctx, path, current.as_ref(), true);
        }
        Some("Matcher") => super::rules_page::matcher_editor(ui, ctx, path, current.as_ref()),
        _ => kind_editor(ui, ctx, path, node, current.as_ref()),
    });
}

fn kind_editor(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, node: Node<'_>, current: Option<&Value>) {
    match node.kind() {
        Kind::Bool => widgets::edit_bool(ui, ctx, path, current.and_then(Value::as_bool).unwrap_or(false)),
        Kind::Integer { min, max } => {
            let v = current.and_then(Value::as_integer).unwrap_or_else(|| min.unwrap_or(0).max(0));
            widgets::edit_int(ui, ctx, path, v, min, max);
        }
        Kind::Number { min, max } => {
            let v = current.and_then(value::as_f64).unwrap_or_else(|| min.unwrap_or(0.0));
            widgets::edit_float(ui, ctx, path, v, min, max);
        }
        Kind::String => {
            let v = current.and_then(Value::as_str).unwrap_or_default().to_owned();
            widgets::edit_string(ui, ctx, path, &v, "");
        }
        Kind::Enum { .. } => {
            let v = current.and_then(Value::as_str).unwrap_or_default().to_owned();
            let options = enum_options(ctx, node);
            widgets::edit_enum(ui, ctx, path, &v, &options);
        }
        Kind::Optional(inner) => match current {
            _ if matches!(inner.kind(), Kind::Bool) => {
                widgets::edit_tristate(ui, ctx, path, current.and_then(Value::as_bool));
            }
            _ if matches!(inner.kind(), Kind::Enum { .. }) => {
                let v = current.and_then(Value::as_str).map(str::to_owned);
                let options = enum_options(ctx, inner);
                optional_enum(ui, ctx, path, v.as_deref(), &options);
            }
            Some(_) => {
                // Use the type specific editor of the inner node.
                match inner.type_name() {
                    Some(_) => simple_editor(ui, ctx, path, inner),
                    None => kind_editor(ui, ctx, path, inner, current),
                }
            }
            None => {
                let inherited = node.default().filter(|d| !d.is_null()).map(|d| d.to_string());
                let text = inherited.map_or_else(|| s::NOT_SET.to_owned(), |d| format!("{} ({d})", s::NOT_SET));
                if ui.button(text).on_hover_text("Click to set a value").clicked()
                    && let Some(v) = inner.default_value()
                {
                    ctx.set(path, v);
                }
            }
        },
        Kind::Array(items) => list_editor(ui, ctx, path, items),
        Kind::Union(alts) if alts.iter().all(|a| scalar(*a)) => scalar_union(ui, ctx, path, &alts, current),
        _ => widgets::edit_inline_toml(ui, ctx, path, current),
    }
}

fn scalar(node: Node<'_>) -> bool {
    matches!(node.kind(), Kind::Bool | Kind::Integer { .. } | Kind::Number { .. } | Kind::String | Kind::Enum { .. })
}

/// A union of scalar shapes (e.g. a workspace given as index or name): one text field. Text
/// that is valid TOML for an accepted shape is stored as that value (`2` is a number, `"2"` a
/// string); any other text is stored as a string when strings are accepted.
fn scalar_union(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, alts: &[Node<'_>], current: Option<&Value>) {
    let display = current.map(|v| union_display(v, alts)).unwrap_or_default();
    let alts: Vec<Node<'_>> = alts.to_vec();
    widgets::buffered_text(ui, ctx, path, display, 160.0, move |text| parse_union(text, &alts));
    ui.label(RichText::new("?").weak())
        .on_hover_text("A number is an index; put text that looks like a number in quotes, e.g. \"2\".");
}

/// How a value of a scalar union is shown: strings that would read as another shape are quoted.
fn union_display(v: &Value, alts: &[Node<'_>]) -> String {
    match v.as_str() {
        Some(s) => match parse_union(s, alts) {
            Ok(Value::String(_)) => s.to_owned(),
            _ => value::to_inline(v),
        },
        None => v.to_string(),
    }
}

fn parse_union(text: &str, alts: &[Node<'_>]) -> Result<Value, String> {
    let t = text.trim();
    if let Ok(v) = value::parse_inline(t)
        && alts.iter().any(|a| a.matches(&v))
    {
        return Ok(v);
    }
    let v = Value::String(t.to_owned());
    if alts.iter().any(|a| a.matches(&v)) { Ok(v) } else { Err("not an accepted value".to_owned()) }
}

/// A choice that may be left unset.
fn optional_enum(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    path: &KeyPath,
    current: Option<&str>,
    options: &[(String, Option<String>)],
) {
    let shown = current.unwrap_or(s::NOT_SET);
    egui::ComboBox::from_id_salt(path).selected_text(shown).width(220.0).show_ui(ui, |ui| {
        if ui.selectable_label(current.is_none(), s::NOT_SET).clicked() && current.is_some() {
            ctx.reset(path);
        }
        for (value, description) in options {
            let resp = ui.selectable_label(current == Some(value.as_str()), value);
            let resp = match description {
                Some(d) => resp.on_hover_text(d),
                None => resp,
            };
            if resp.clicked() && current != Some(value.as_str()) {
                ctx.set(path, Value::String(value.clone()));
            }
        }
    });
}

/// A list of simple values: one editor per element with a "⋯" menu (move, remove) and an add
/// button.
fn list_editor(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, items: Node<'_>) {
    let own = ctx.doc.own_items(path);
    ui.vertical(|ui| {
        let len = own.len();
        for i in 0..len {
            let p = path.index(i);
            ui.horizontal(|ui| {
                simple_editor(ui, ctx, &p, items);
                widgets::problem_icon(ui, ctx, &p);
                if let Some(op) = widgets::element_menu(ui, i, len) {
                    widgets::apply_element_op(ctx, path, i, op);
                }
            });
        }
        if ui.small_button(s::ADD).clicked() {
            let v = items.default_value().unwrap_or_else(|| Value::String(String::new()));
            ctx.insert(path, len, v);
        }
        widgets::appended_note(ui, ctx, path, value::display_short);
    });
}

/// Commands of a binding or click action: one command field per command. With `add_inline`, a
/// single command has a ➕ button that adds another one (rows with a "⋯" menu offer it there).
pub(crate) fn actions_editor(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    path: &KeyPath,
    current: Option<&Value>,
    add_inline: bool,
) {
    let commands = current.map(crate::hotkeys::actions).unwrap_or_default();
    ui.vertical(|ui| {
        if commands.len() <= 1 {
            let text = commands.first().cloned().unwrap_or_default();
            ui.horizontal(|ui| {
                widgets::edit_command(ui, ctx, path, &text, 260.0);
                if add_inline && ui.small_button("➕").on_hover_text(s::ADD_COMMAND).clicked() {
                    // A placeholder the user replaces (it is valid, so nothing turns red).
                    ctx.set(path, crate::hotkeys::actions_value(&[text.clone(), "retile".into()]));
                }
            });
            return;
        }
        let len = commands.len();
        for i in 0..len {
            ui.horizontal(|ui| {
                widgets::edit_command(ui, ctx, &path.index(i), &commands[i], 240.0);
                if let Some(op) = widgets::menu(ui, &widgets::element_items(i, len, "Remove this command")) {
                    if op == widgets::ElementOp::Remove && len == 2 {
                        // Back to a single command (plain string).
                        let rest = commands[1 - i].clone();
                        ctx.set(path, Value::String(rest));
                    } else {
                        widgets::apply_element_op(ctx, path, i, op);
                    }
                }
            });
        }
        if ui.small_button(s::ADD).on_hover_text(s::ADD_COMMAND).clicked() {
            ctx.insert(path, len, Value::String("retile".into()));
        }
    });
}

/// Tables, maps and lists of tables.
fn compound(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, node: Node<'_>) {
    let title = label_of(path);
    let worst = ctx.doc.worst_under(path);
    let mut header = RichText::new(&title).strong();
    if let Some(sev) = worst {
        header =
            header.color(if sev == crate::validation::Severity::Error { widgets::ERROR } else { widgets::WARNING });
    }
    let description = node.description().map(str::to_owned);
    match node.kind() {
        Kind::Optional(inner) if ctx.value(path).is_none() => {
            ui.horizontal(|ui| {
                ui.add_enabled_ui(!ctx.locked(path), |ui| {
                    let resp = ui.button(format!("➕ {title}"));
                    let resp = match &description {
                        Some(d) => resp.on_hover_text(d),
                        None => resp,
                    };
                    if resp.clicked()
                        && let Some(v) = inner.default_value()
                    {
                        ctx.set(path, v);
                    }
                });
            });
        }
        Kind::Optional(inner) => compound(ui, ctx, path, inner),
        Kind::Array(items) if is_simple(items) => {
            // A labelled list of simple values.
            ui.horizontal(|ui| {
                widgets::label_with_help(ui, ctx, path, &title, help_of(path), description.as_deref());
                widgets::status(ui, ctx, path);
            });
            ui.indent((path, "list"), |ui| {
                ui.add_enabled_ui(!ctx.locked(path), |ui| list_editor(ui, ctx, path, items));
            });
        }
        Kind::Array(items) => {
            let open = ctx.highlight_inside(path).then_some(true);
            let resp = egui::CollapsingHeader::new(header).id_salt(path).default_open(true).open(open).show(ui, |ui| {
                if let Some(d) = &description {
                    widgets::hint(ui, d);
                }
                object_list(ui, ctx, path, items);
            });
            ctx.take_highlight(path, &resp.header_response);
        }
        Kind::Object { .. } => {
            let open = ctx.highlight_inside(path).then_some(true);
            let header = egui::CollapsingHeader::new(header).id_salt(path).default_open(path.len() <= 2).open(open);
            let resp = header.show(ui, |ui| {
                if let Some(d) = help_of(path).or(description.as_deref()) {
                    widgets::hint(ui, d);
                }
                ui.horizontal(|ui| {
                    widgets::status(ui, ctx, path);
                });
                section(ui, ctx, path, &[]);
            });
            ctx.take_highlight(path, &resp.header_response);
        }
        _ => {
            widgets::grid(ui, path, |ui| {
                widgets::row(ui, ctx, path, &title, description.as_deref(), |ui, ctx| {
                    widgets::edit_inline_toml(ui, ctx, path, ctx.doc.effective_value(path).cloned().as_ref());
                });
            });
        }
    }
}

/// A short title for an element of a list of tables.
pub(crate) fn element_title(v: &Value, index: usize) -> String {
    let t = v.as_table();
    let named =
        t.and_then(|t| ["name", "wallpaper", "exe", "id"].iter().find_map(|k| t.get(*k).and_then(Value::as_str)));
    match named {
        Some(n) => format!("{}: {n}", index + 1),
        None => format!("#{}", index + 1),
    }
}

/// A collapsible section with `menu` (a "⋯" menu, drawn right of the title) in its header;
/// it opens when the highlight is inside `path`. Returns what `menu` returned.
pub(crate) fn collapsing_with_menu<R: Default>(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    path: &KeyPath,
    title: RichText,
    default_open: bool,
    menu: impl FnOnce(&mut Ui, &mut Ctx<'_>) -> R,
    body: impl FnOnce(&mut Ui, &mut Ctx<'_>),
) -> R {
    let id = ui.make_persistent_id(path);
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, default_open);
    if ctx.highlight_inside(path) {
        state.set_open(true);
    }
    let mut chosen = None;
    let mut title_clicked = false;
    let mut header = state.show_header(ui, |ui| {
        let resp = ui.add(egui::Label::new(title).sense(egui::Sense::click()));
        title_clicked = resp.clicked();
        ctx.take_highlight(path, &resp);
        chosen = Some(menu(ui, ctx));
    });
    // A click on the title opens and closes the section, like the triangle.
    if title_clicked {
        header.toggle();
    }
    header.body(|ui| body(ui, ctx));
    chosen.unwrap_or_default()
}

/// A list of tables: each element is a collapsible section with a "⋯" menu (move, remove).
pub(crate) fn object_list(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, items: Node<'_>) {
    let own = ctx.doc.own_items(path);
    let len = own.len();
    let locked = ctx.locked(path);
    for (i, element) in own.iter().enumerate() {
        let p = path.index(i);
        let mut title = RichText::new(element_title(element, i));
        if let Some(sev) = ctx.doc.worst_under(&p) {
            title =
                title.color(if sev == crate::validation::Severity::Error { widgets::ERROR } else { widgets::WARNING });
        }
        let op = collapsing_with_menu(
            ui,
            ctx,
            &p,
            title,
            false,
            |ui, _| ui.add_enabled_ui(!locked, |ui| widgets::element_menu(ui, i, len)).inner,
            |ui, ctx| {
                ui.add_enabled_ui(!locked, |ui| match items.non_null().kind() {
                    Kind::Object { .. } => section(ui, ctx, &p, &[]),
                    _ => field(ui, ctx, &p),
                });
            },
        );
        if let Some(op) = op {
            widgets::apply_element_op(ctx, path, i, op);
        }
    }
    ui.add_enabled_ui(!locked, |ui| {
        if ui.button(s::ADD).clicked() {
            let v = items.default_value().unwrap_or_else(|| Value::Table(toml::Table::new()));
            ctx.insert(path, len, v);
        }
    });
    widgets::appended_note(ui, ctx, path, |v| element_title(v, 0));
}

/// The entries of a map (a table with arbitrary keys), with add and remove.
fn map_entries(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, extra: Node<'_>, fixed: &[&str]) {
    let entries: Vec<String> = ctx
        .doc
        .effective_value(path)
        .and_then(Value::as_table)
        .map(|t| t.keys().filter(|k| !fixed.contains(&k.as_str())).cloned().collect())
        .unwrap_or_default();
    let simple = is_simple(extra);
    if simple && !entries.is_empty() {
        widgets::grid(ui, (path, "entries"), |ui| {
            for key in &entries {
                let p = path.key(key.clone());
                widgets::label(ui, ctx, &p, key, extra.description());
                ui.add_enabled_ui(!ctx.locked(&p), |ui| simple_editor(ui, ctx, &p, extra));
                ui.horizontal(|ui| {
                    widgets::status_icons(ui, ctx, &p);
                    ui.add_enabled_ui(!ctx.locked(&p), |ui| {
                        if remove_menu(ui, ctx, &p, key) {
                            ctx.reset(&p);
                        }
                    });
                });
                ui.end_row();
            }
        });
    } else {
        for key in &entries {
            let p = path.key(key.clone());
            let locked = ctx.locked(&p);
            let remove = collapsing_with_menu(
                ui,
                ctx,
                &p,
                RichText::new(key).strong(),
                false,
                |ui, ctx| ui.add_enabled_ui(!locked, |ui| remove_menu(ui, ctx, &p, key)).inner,
                |ui, ctx| section(ui, ctx, &p, &[]),
            );
            if remove {
                ctx.reset(&p);
            }
        }
    }
    if ctx.locked(path) {
        return;
    }
    ui.horizontal(|ui| {
        let name = ctx.state.new_keys.entry(path.clone()).or_default();
        ui.add(egui::TextEdit::singleline(name).hint_text("new entry name").desired_width(180.0));
        let name = name.trim().to_owned();
        // Also an existing key combination in another spelling (binding tables).
        let exists = entries.contains(&name) || (!name.is_empty() && ctx.value(&path.key(name.clone())).is_some());
        if ui.add_enabled(!name.is_empty() && !exists, egui::Button::new(s::ADD)).clicked() {
            let v = extra.default_value().unwrap_or_else(|| Value::Table(toml::Table::new()));
            ctx.set(&path.key(name), v);
            ctx.state.new_keys.remove(path);
        }
    });
}

/// The "⋯" menu of a map entry the user file contains: removing it (entries of the machine
/// defaults cannot be removed from the file). Returns whether removing was chosen.
fn remove_menu(ui: &mut Ui, ctx: &Ctx<'_>, path: &KeyPath, key: &str) -> bool {
    if ctx.doc.user_value(path).is_none() {
        return false;
    }
    let label = match ctx.doc.inherited_value(path) {
        None => format!("Remove \"{key}\""),
        Some(_) => format!("Restore the default of \"{key}\""),
    };
    widgets::menu(ui, &[widgets::MenuItem::new((), label)]).is_some()
}

/// Every top level section of the configuration (the "All settings" page).
pub(crate) fn everything(ui: &mut Ui, ctx: &mut Ctx<'_>, sections: &[String]) {
    for name in sections {
        let p = KeyPath::root().key(name.clone());
        let worst = ctx.doc.worst_under(&p);
        let mut title = RichText::new(humanize(name)).strong().size(widgets::SECTION_SIZE);
        if let Some(sev) = worst {
            title =
                title.color(if sev == crate::validation::Severity::Error { widgets::ERROR } else { widgets::WARNING });
        }
        let open = ctx.highlight_inside(&p).then_some(true);
        egui::CollapsingHeader::new(title).id_salt(("all", name)).open(open).show(ui, |ui| {
            let schema = ctx.doc.schema_arc();
            match schema.node_at(&p, None).map(|n| n.non_null().kind()) {
                Some(Kind::Object { .. }) => section(ui, ctx, &p, &[]),
                _ => field(ui, ctx, &p),
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::Schema;

    #[test]
    fn index_or_name_fields() {
        let schema = Schema::new(crate::backend::config::schema_json());
        let node = schema.node_at(&KeyPath::parse("rules[0].workspace"), None).unwrap().non_null();
        let Kind::Union(alts) = node.kind() else { panic!("workspace is index or name") };
        assert_eq!(parse_union("2", &alts), Ok(Value::Integer(2)));
        assert_eq!(parse_union("\"2\"", &alts), Ok(Value::String("2".into())));
        assert_eq!(parse_union(" web ", &alts), Ok(Value::String("web".into())));
        assert_eq!(parse_union("true", &alts), Ok(Value::String("true".into())));
        assert_eq!(union_display(&Value::String("2".into()), &alts), "\"2\"");
        assert_eq!(union_display(&Value::String("web".into()), &alts), "web");
        assert_eq!(union_display(&Value::Integer(1), &alts), "1");
        // Simple values become grid rows, lists and tables are blocks.
        let simple = |p: &str| is_simple(schema.node_at(&KeyPath::parse(p), None).unwrap());
        assert!(simple("general.resize_delta"));
        assert!(simple("rules[0].exe"));
        assert!(simple("border.colors.single"));
        assert!(!simple("general.default_workspaces"));
        assert!(!simple("border.colors"));
        let named = toml::from_str::<toml::Table>("name = \"x\"").map(Value::Table).unwrap();
        assert_eq!(element_title(&named, 0), "1: x");
    }
}
