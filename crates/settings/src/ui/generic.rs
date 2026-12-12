//! The generic editor: renders any part of the configuration from the JSON schema, so every key
//! is editable even without a dedicated page (including keys added in future versions).
//!
//! Simple values (booleans, numbers, text, choices, colours, lengths, commands, optional values
//! and lists of simple values) become rows of a grid; tables, maps and lists of tables become
//! collapsible sections. Anything else is edited as inline TOML text.

use eframe::egui::{self, RichText, Ui};
use toml::Value;

use crate::choices::{self, Choice};
use crate::document::Source;
use crate::keypath::{KeyPath, Seg};
use crate::schema::{Kind, Node};
use crate::strings::{self as s, humanize};
use crate::value;

use super::icons::{self, Symbol};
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
    if let Some((label, _)) = s::setting_for(path) {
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
    s::setting_for(path).map(|(_, help)| help)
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
    // Fields that do not apply to this table (the keys of another RGB backend) are not shown;
    // the ones that are set anyway are listed below the others.
    let unused = choices::unused_fields(path, ctx.doc.effective_value(path));
    let shown: Vec<&str> = names.iter().copied().filter(|n| !unused.iter().any(|u| u.key == *n)).collect();
    let order = ctx.doc.field_order(path, &shown);
    let nodes: Vec<(KeyPath, Node<'_>)> = order
        .iter()
        .filter_map(|n| fields.iter().find(|(f, _)| f == n).map(|(_, node)| (path.key(n.clone()), *node)))
        .collect();
    render_fields(ui, ctx, path, &nodes);
    let set: Vec<&choices::Unused> =
        unused.iter().filter(|u| names.contains(&u.key) && is_set(ctx, &path.key(u.key))).collect();
    unused_fields(ui, ctx, path, &set);
    if let Some(extra) = extra {
        map_entries(ui, ctx, path, extra, &names);
    }
}

/// Fields that are set but do not apply ([`choices::unused_fields`]): their value, why it has no
/// effect, and a button that removes it.
fn unused_fields(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, unused: &[&choices::Unused]) {
    if unused.is_empty() {
        return;
    }
    // A box with a dashed edge and a bold title (Scry's `.unused`).
    widgets::dashed_box(ui, |ui| unused_list(ui, ctx, path, unused));
}

/// The rows of [`unused_fields`].
fn unused_list(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, unused: &[&choices::Unused]) {
    ui.label(RichText::new(s::NOT_USED).strong().color(widgets::warning()));
    widgets::grid(ui, (path, "unused"), |ui| {
        for u in unused {
            let p = path.key(u.key);
            widgets::label_with_help(ui, ctx, &p, &label_of(&p), Some(&u.reason), None);
            ui.horizontal(|ui| {
                let shown = ctx.value(&p).map(|v| value::display_short(&v)).unwrap_or_default();
                ui.label(RichText::new(shown).monospace());
                let locked = ctx.locked(&p);
                if ui
                    .add_enabled(!locked && ctx.doc.user_value(&p).is_some(), egui::Button::new(s::REMOVE).small())
                    .on_hover_text(s::NOT_USED_REMOVE_HINT)
                    .clicked()
                {
                    ctx.reset(&p);
                }
                widgets::problem_icon(ui, ctx, &p);
            });
            ui.end_row();
        }
    });
}

/// The keys [`section`] shows for the table at `path` with `skip` (fixed fields only).
pub(crate) fn section_keys(ctx: &Ctx<'_>, path: &KeyPath, skip: &[&str]) -> Vec<String> {
    let schema = ctx.doc.schema_arc();
    let Some(Kind::Object { fields, .. }) = schema.node_at(path, Some(ctx.doc.user())).map(|n| n.non_null().kind())
    else {
        return Vec::new();
    };
    let unused = choices::unused_fields(path, ctx.doc.effective_value(path));
    let names: Vec<&str> =
        fields.iter().map(|(n, _)| *n).filter(|n| !skip.contains(n) && !unused.iter().any(|u| u.key == *n)).collect();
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
                let help = help_of(path);
                let description = node.description().map(str::to_owned);
                widgets::row_with_help(ui, ctx, path, &text, help, description.as_deref(), |ui, ctx| {
                    simple_editor(ui, ctx, path, *node);
                });
            }
        });
        pending.clear();
    };
    for entry in nodes {
        // A list of monitors is one editor, not a block of single entries.
        if is_simple(entry.1) || super::monitor_list::form(&entry.0, entry.1).is_some() {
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

/// The editor the generic editor uses for a value: chosen from the schema and the option sources
/// ([`choices::SOURCES`]) without drawing anything, so that the tests can check it for every key
/// of the schema.
#[derive(Debug, Clone)]
pub(crate) enum Editor<'a> {
    Color,
    Length,
    Command,
    /// The commands of a binding or an action (a table of application entries is TOML text).
    Actions,
    /// A window condition of a rule.
    Matcher,
    /// A list of monitors (the bar, its overrides, a wallpaper widget): every, the primary or
    /// these monitors ([`super::monitor_list`]).
    Monitors(super::monitor_list::Form),
    /// A parameter of a wallpaper or effect package: the editor its manifest declares
    /// ([`super::fx::param_value_editor`]).
    Param,
    Bool,
    /// An optional true/false: not set, yes, no.
    Tristate,
    Integer {
        min: Option<i64>,
        max: Option<i64>,
    },
    Number {
        min: Option<f64>,
        max: Option<f64>,
    },
    /// Free text.
    Text,
    /// A choice of the listed values (and other values where they are allowed).
    Choice(ChoiceSpec<'a>),
    /// A value that may be absent: a button sets it, then the inner editor edits it.
    Optional(Box<Editor<'a>>, Node<'a>),
    /// A list of simple values.
    List(Node<'a>),
    /// A union of scalar shapes without listed values, as text.
    UnionText(Vec<Node<'a>>),
    /// Inline TOML text (the universal fallback).
    Toml,
}

/// What a choice offers.
#[derive(Debug, Clone)]
pub(crate) struct ChoiceSpec<'a> {
    /// The node whose fixed values are listed: an enumeration, or a union with enumerated or
    /// true/false alternatives (none for a field with only a source).
    pub node: Node<'a>,
    /// Where further values come from.
    pub source: Option<choices::Source>,
    /// "Not set" is one of the choices.
    pub optional: bool,
    /// How another value is typed (`None`: only the listed values are allowed).
    pub other: Option<Other<'a>>,
}

/// The editor of a value that is not one of the listed ones.
#[derive(Debug, Clone)]
pub(crate) enum Other<'a> {
    Text,
    Integer {
        min: Option<i64>,
        max: Option<i64>,
    },
    /// Text that is read as the first fitting alternative ([`parse_union`]).
    Union(Vec<Node<'a>>),
}

/// The editor of the value at `path` described by `node`.
pub(crate) fn editor_for<'a>(node: Node<'a>, path: &KeyPath) -> Editor<'a> {
    if let Some(form) = super::monitor_list::form(path, node) {
        return Editor::Monitors(form);
    }
    match node.type_name() {
        Some("Color") => Editor::Color,
        Some("Length") => Editor::Length,
        Some("Command") => Editor::Command,
        Some("Actions" | "Binding") => Editor::Actions,
        Some("Matcher") => Editor::Matcher,
        Some("ParamValue") => Editor::Param,
        _ => shape_editor(node, path),
    }
}

fn shape_editor<'a>(node: Node<'a>, path: &KeyPath) -> Editor<'a> {
    let source = choices::source_for(path);
    let choice = |other: Option<Other<'a>>| Editor::Choice(ChoiceSpec { node, source, optional: false, other });
    match node.kind() {
        Kind::Bool => Editor::Bool,
        Kind::Integer { min, max } if source.is_some() => choice(Some(Other::Integer { min, max })),
        Kind::Integer { min, max } => Editor::Integer { min, max },
        Kind::Number { min, max } => Editor::Number { min, max },
        Kind::String if source.is_some() => choice(Some(Other::Text)),
        Kind::String => Editor::Text,
        // Values matching the pattern of an open enumeration (`custom:<name>` layouts) are
        // listed by `enum_options`.
        Kind::Enum { .. } => choice(None),
        Kind::Optional(inner) if matches!(inner.kind(), Kind::Bool) => Editor::Tristate,
        Kind::Optional(inner) => match editor_for(inner, path) {
            Editor::Choice(spec) => Editor::Choice(ChoiceSpec { optional: true, ..spec }),
            editor => Editor::Optional(Box::new(editor), inner),
        },
        Kind::Array(items) => Editor::List(items),
        Kind::Union(alts) if source.is_some() || alts.iter().any(|a| has_fixed_values(*a)) => {
            let open = alts.iter().any(|a| !closed(*a));
            choice(open.then(|| Other::Union(alts.clone())))
        }
        Kind::Union(alts) if alts.iter().all(|a| scalar(*a)) => Editor::UnionText(alts),
        _ => Editor::Toml,
    }
}

/// Whether the schema lists the values of `node` (or of the alternative it is).
pub(crate) fn has_fixed_values(node: Node<'_>) -> bool {
    match node.kind() {
        Kind::Enum { options, .. } => !options.is_empty(),
        Kind::Bool => true,
        Kind::Optional(inner) => has_fixed_values(inner),
        _ => false,
    }
}

/// Whether the alternative `node` of a union allows only listed values.
fn closed(node: Node<'_>) -> bool {
    match node.kind() {
        Kind::Enum { open, .. } => open.is_none(),
        Kind::Bool => true,
        _ => false,
    }
}

/// The values the schema lists for `node`: the options of an enumeration (with the custom
/// layouts for layout fields), or those of the enumerated and true/false alternatives of a union.
pub(crate) fn fixed_values(ctx: &Ctx<'_>, node: Node<'_>) -> Vec<Choice> {
    let option = |(value, description): (String, Option<String>)| {
        let choice = Choice::text(&value);
        match description {
            Some(d) => choice.hint(d),
            None => choice,
        }
    };
    match node.non_null().kind() {
        Kind::Enum { .. } => enum_options(ctx, node).into_iter().map(option).collect(),
        Kind::Union(alts) => {
            let mut out: Vec<Choice> = Vec::new();
            for a in alts {
                match a.kind() {
                    Kind::Enum { .. } => out.extend(enum_options(ctx, a).into_iter().map(option)),
                    Kind::Bool => {
                        for b in [true, false] {
                            let choice = Choice::new(Value::Boolean(b), b.to_string());
                            out.push(match a.description() {
                                Some(d) => choice.hint(d),
                                None => choice,
                            });
                        }
                    }
                    _ => {}
                }
            }
            out
        }
        _ => Vec::new(),
    }
}

/// The editor of a simple value (one grid cell), as [`editor_for`] picks it: also for pages with
/// their own layout, which get the choices of the schema and of the option sources this way
/// (the node: `ctx.doc.schema_arc().node_at(path, Some(ctx.doc.user()))`).
pub(crate) fn simple_editor(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, node: Node<'_>) {
    // Values inside list elements (e.g. a rule's `enforce`) have no layer below them: an unset
    // value shows the schema default (nothing is written until it is changed).
    let current = ctx.value(path).or_else(|| node.default().and_then(value::from_json));
    let editor = editor_for(node, path);
    ui.horizontal(|ui| render(ui, ctx, path, node, &editor, current.as_ref()));
}

fn render(
    ui: &mut Ui,
    ctx: &mut Ctx<'_>,
    path: &KeyPath,
    node: Node<'_>,
    editor: &Editor<'_>,
    current: Option<&Value>,
) {
    match editor {
        Editor::Color => widgets::edit_color(ui, ctx, path, current),
        Editor::Length => widgets::edit_length(ui, ctx, path, current),
        Editor::Command => {
            let text = current.and_then(Value::as_str).unwrap_or_default().to_owned();
            widgets::edit_command(ui, ctx, path, &text, 260.0);
        }
        Editor::Actions if current.is_none_or(|v| !v.is_table()) => actions_editor(ui, ctx, path, current, true),
        Editor::Actions => {
            let shape = shape_editor(node, path);
            render(ui, ctx, path, node, &shape, current);
        }
        Editor::Matcher => super::rules_page::matcher_editor(ui, ctx, path, current),
        Editor::Param => super::fx::param_value_editor(ui, ctx, path, current),
        Editor::Monitors(form) => super::monitor_list::editor(ui, ctx, path, *form),
        Editor::Bool => widgets::edit_bool(ui, ctx, path, current.and_then(Value::as_bool).unwrap_or(false)),
        Editor::Tristate => widgets::edit_tristate(ui, ctx, path, current.and_then(Value::as_bool)),
        Editor::Integer { min, max } => {
            let v = current.and_then(Value::as_integer).unwrap_or_else(|| unset_integer(*min, *max));
            widgets::edit_int(ui, ctx, path, v, *min, *max);
        }
        Editor::Number { min, max } => {
            let v = current.and_then(value::as_f64).unwrap_or_else(|| unset_number(*min, *max));
            widgets::edit_float(ui, ctx, path, v, *min, *max);
        }
        Editor::Text => {
            let v = current.and_then(Value::as_str).unwrap_or_default().to_owned();
            match unset_display(path, &v).filter(|_| widgets::is_unset(ctx, path)) {
                // A default that names another program: an empty field with a neutral hint.
                Some(hint) => widgets::edit_string(ui, ctx, path, "", hint),
                None => widgets::edit_string(ui, ctx, path, &v, ""),
            }
        }
        Editor::Choice(spec) => choice_editor(ui, ctx, path, spec, current),
        Editor::Optional(inner, inner_node) => match current {
            Some(_) => render(ui, ctx, path, *inner_node, inner, current),
            None => {
                let inherited = node.default().filter(|d| !d.is_null()).map(|d| d.to_string());
                let text = inherited.map_or_else(|| s::NOT_SET.to_owned(), |d| format!("{} ({d})", s::NOT_SET));
                if ui.button(widgets::unset_text(text)).on_hover_text("Click to set a value").clicked()
                    && let Some(v) = inner_node.default_value()
                {
                    ctx.set(path, v);
                }
            }
        },
        Editor::List(items) => list_editor(ui, ctx, path, *items),
        Editor::UnionText(alts) => scalar_union(ui, ctx, path, alts, current),
        Editor::Toml => widgets::edit_inline_toml(ui, ctx, path, current),
    }
}

/// What a text that is not set shows instead of its default `value` when that default names one
/// of the programs the import supports (the settings never show those names): "the community
/// list" for the download address of the community rules, "default" for any other. `None`: the
/// default is shown as it is.
pub(crate) fn unset_display(path: &KeyPath, value: &str) -> Option<&'static str> {
    if !s::names_other_programs(value) {
        return None;
    }
    Some(if *path == KeyPath::parse("community_rules.url") { s::COMMUNITY_LIST } else { s::DEFAULT_LABEL })
}

/// What an integer without a value and without a default in the schema shows: 0, the value
/// Tessera uses for such keys (they are left out of the file when they are 0, e.g. `rotation`),
/// or the nearest end of the range when 0 is outside it. Never just the lower end of the range
/// (P6v9-N1: an unset rotation showed −360°).
pub(crate) fn unset_integer(min: Option<i64>, max: Option<i64>) -> i64 {
    let v = min.map_or(0, |m| m.max(0));
    max.map_or(v, |m| v.min(m))
}

/// [`unset_integer`] for decimal numbers.
pub(crate) fn unset_number(min: Option<f64>, max: Option<f64>) -> f64 {
    let v = min.map_or(0.0, |m| m.max(0.0));
    max.map_or(v, |m| v.min(m))
}

/// A choice: a combo box of the listed values (the schema's and the source's), "not set" for
/// optional values and "Other value…" where other values are allowed, which shows the text
/// field of [`Other`]. A value that is not listed is shown (with its text field) and kept.
/// Without the data of its source the field is that text field, with the reason as a hint.
fn choice_editor(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, spec: &ChoiceSpec<'_>, current: Option<&Value>) {
    let mut items = fixed_values(ctx, spec.node);
    let mut open = spec.other.is_some();
    let mut note = None;
    let mut spelling = choices::Spelling::Exact;
    if let Some(source) = spec.source {
        let found = choices::choices(source, path, &ctx.known());
        open &= found.open;
        note.clone_from(&found.note);
        spelling = found.spelling;
        if !found.available && items.is_empty() {
            other_editor(ui, ctx, path, spec, current);
            widgets::note_icon(ui, note.as_deref());
            return;
        }
        for item in found.items {
            if !items.iter().any(|i| choices::same_value(&i.value, &item.value)) {
                items.push(item);
            }
        }
    }
    let typing = ctx.state.custom_values.contains(path);
    // A value in another spelling that Tessera reads the same (`d_led1`) is that choice.
    let selected = current.and_then(|v| items.iter().position(|c| spelling.same(&c.value, v)));
    // Not set in the file: "Default (x)" with the value Tessera uses (the built-in or machine
    // default), where there is one (Scry); a value of the policy is shown as it is.
    let source = ctx.doc.source(path);
    let by_default = matches!(source, Source::Builtin | Source::Machine | Source::Unset);
    let default_known = (by_default && current.is_some() && selected.is_some())
        || ctx.doc.inherited_value(path).is_some()
        || spec.node.default().is_some_and(|d| !d.is_null());
    // The text is made only where it is shown (an unset choice, the open list): a frame with
    // many choices set in the file does not build it.
    let unset = |ctx: &Ctx<'_>| {
        let default = match (by_default, current, selected) {
            (true, Some(_), Some(i)) => Some(default_text(&items[i].label)),
            _ => default_label(ctx, path, spec.node, &items),
        };
        default.unwrap_or_else(|| s::NOT_SET.to_owned())
    };
    let offers_default = spec.optional || default_known;
    // (text, whether it stands for a value that is not set: then it is in the weak colour).
    let (shown, shown_unset) = match (current, selected) {
        _ if typing => (s::OTHER_VALUE.to_owned(), false),
        _ if by_default && default_known => (unset(ctx), true),
        (None, _) if spec.optional => (unset(ctx), true),
        (None, _) => (s::DEFAULT_SUFFIX.to_owned(), true),
        (Some(_), Some(i)) => (items[i].label.clone(), by_default),
        // Another value of an open list (a command, an angle) is edited in the text field.
        (Some(_), None) if open => (s::OTHER_VALUE.to_owned(), false),
        (Some(v), None) => (format!("{} ({})", value::display_short(v), s::NOT_LISTED), false),
    };
    let mut chosen: Option<Option<Value>> = None;
    let mut other = false;
    let combo = widgets::combo((path, "choice")).selected_text(widgets::value_text(shown, shown_unset));
    combo.width(220.0).show_ui(ui, |ui| {
        // The first entry removes the value from the file: "Default (x)", or "not set".
        let first = widgets::unset_text(unset(ctx));
        if offers_default && ui.selectable_label((by_default || current.is_none()) && !typing, first).clicked() {
            chosen = Some(None);
        }
        for (i, item) in items.iter().enumerate() {
            let resp = ui.selectable_label(selected == Some(i) && !typing && !by_default, &item.label);
            let resp = match &item.hint {
                Some(h) => resp.on_hover_text(h),
                None => resp,
            };
            if resp.clicked() {
                chosen = Some(Some(item.value.clone()));
            }
        }
        if open {
            ui.separator();
            if ui.selectable_label(typing, s::OTHER_VALUE).on_hover_text(s::OTHER_VALUE_HINT).clicked() {
                other = true;
            }
        }
    });
    match chosen {
        Some(choice) => {
            ctx.state.custom_values.remove(path);
            match choice {
                // Choosing the default's value writes it (it then stays when the default changes).
                Some(v) if by_default || current.is_none_or(|c| !spelling.same(&v, c)) => ctx.set(path, v),
                None if current.is_some() && !by_default => ctx.reset(path),
                _ => {}
            }
        }
        None if other => {
            ctx.state.custom_values.insert(path.clone());
        }
        None => {}
    }
    let unlisted = current.is_some() && selected.is_none();
    if spec.other.is_some() && (ctx.state.custom_values.contains(path) || unlisted) {
        other_editor(ui, ctx, path, spec, current);
        // Back to the list after "Other value…" (a value that is not listed keeps its field).
        if ctx.state.custom_values.contains(path)
            && ui.small_button(s::BACK_TO_LIST).on_hover_text(s::BACK_TO_LIST_HINT).clicked()
        {
            ctx.state.custom_values.remove(path);
        }
    }
    widgets::note_icon(ui, note.as_deref());
}

/// "Default (x)" for a choice that is not set, with the value Tessera uses (the machine
/// default or the schema's), as the list names it; `None` when there is none.
fn default_label(ctx: &Ctx<'_>, path: &KeyPath, node: Node<'_>, items: &[Choice]) -> Option<String> {
    let shown = match ctx.doc.inherited_value(path) {
        Some(v) => value::display_short(v),
        None => {
            let d = node.default().filter(|d| !d.is_null())?;
            d.as_str().map_or_else(|| d.to_string(), str::to_owned)
        }
    };
    let label = items.iter().find(|i| value::display_short(&i.value) == shown).map_or(shown, |i| i.label.clone());
    Some(default_text(&label))
}

/// "Default (x)" for the choice labelled `label`, without a "(default)" the label itself has
/// (P6v10-N7: not "Default (1080 px (default))").
fn default_text(label: &str) -> String {
    let label = label.strip_suffix(s::DEFAULT_SUFFIX).map_or(label, str::trim_end);
    format!("{} ({label})", s::DEFAULT_LABEL)
}

/// The text field of a choice for a value that is not listed.
fn other_editor(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, spec: &ChoiceSpec<'_>, current: Option<&Value>) {
    match &spec.other {
        Some(Other::Text) => {
            let mut text = current.and_then(Value::as_str).unwrap_or_default().to_owned();
            let resp = ui.add(widgets::field(&mut text).desired_width(200.0));
            if resp.changed() {
                // An optional value that is emptied is removed (not written as "").
                if text.is_empty() && spec.optional {
                    ctx.reset(path);
                } else {
                    ctx.set(path, Value::String(text));
                }
            }
            if resp.lost_focus() {
                ctx.doc.end_edit();
            }
        }
        Some(Other::Integer { min, max }) => {
            let v = current.and_then(Value::as_integer).unwrap_or_else(|| unset_integer(*min, *max));
            widgets::edit_int(ui, ctx, path, v, *min, *max);
        }
        Some(Other::Union(alts)) => scalar_union(ui, ctx, path, alts, current),
        None => widgets::edit_inline_toml(ui, ctx, path, current),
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
        match unchosen_values(ctx, path, items) {
            // A list of fixed values offers the ones it does not contain yet.
            Some(free) => {
                if !free.is_empty() {
                    let mut picked = None;
                    widgets::combo((path, "add")).selected_text(s::ADD).width(150.0).show_ui(ui, |ui| {
                        for c in &free {
                            let resp = ui.selectable_label(false, &c.label);
                            let resp = match &c.hint {
                                Some(h) => resp.on_hover_text(h),
                                None => resp,
                            };
                            if resp.clicked() {
                                picked = Some(c.value.clone());
                            }
                        }
                    });
                    if let Some(v) = picked {
                        ctx.insert(path, len, v);
                    }
                }
            }
            None => {
                if icons::button(ui, true, Symbol::Plus, s::ADD, true).clicked() {
                    let v = items.default_value().unwrap_or_else(|| Value::String(String::new()));
                    ctx.insert(path, len, v);
                }
            }
        }
        widgets::appended_note(ui, ctx, path, value::display_short);
    });
}

/// For a list of fixed values (a closed enumeration, e.g. the `options` of a rule): the values
/// that it does not contain yet. `None` for other lists.
pub(crate) fn unchosen_values(ctx: &Ctx<'_>, path: &KeyPath, items: Node<'_>) -> Option<Vec<Choice>> {
    let Kind::Enum { options, open: None } = items.non_null().kind() else { return None };
    if options.is_empty() {
        return None;
    }
    let present = ctx.value(path).and_then(|v| v.as_array().cloned()).unwrap_or_default();
    Some(
        fixed_values(ctx, items)
            .into_iter()
            .filter(|c| !present.iter().any(|v| choices::same_value(v, &c.value)))
            .collect(),
    )
}

/// Commands of a binding or click action: one command field per command. With `add_inline`, a
/// single command has a plus button that adds another one (rows with a "more" menu offer it there).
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
                if add_inline
                    && icons::icon_button(ui, true, Symbol::Plus, s::ADD_COMMAND, icons::SIZE_SMALL, true).clicked()
                {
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
        if icons::button(ui, true, Symbol::Plus, s::ADD, true).on_hover_text(s::ADD_COMMAND).clicked() {
            ctx.insert(path, len, Value::String("retile".into()));
        }
    });
}

/// Tables, maps and lists of tables.
fn compound(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, node: Node<'_>) {
    let title = label_of(path);
    let help = help_of(path);
    let worst = ctx.doc.worst_under(path);
    let header = widgets::marked(RichText::new(&title), worst);
    let description = node.description().map(str::to_owned);
    match node.kind() {
        Kind::Optional(inner) if ctx.value(path).is_none() => {
            ui.horizontal(|ui| {
                ui.add_enabled_ui(!ctx.locked(path), |ui| {
                    let resp = icons::button(ui, true, Symbol::Plus, title.as_str(), false);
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
                widgets::label_with_help(ui, ctx, path, &title, help, description.as_deref());
                widgets::status(ui, ctx, path);
            });
            ui.indent((path, "list"), |ui| {
                ui.add_enabled_ui(!ctx.locked(path), |ui| list_editor(ui, ctx, path, items));
            });
        }
        Kind::Array(items) => {
            let open = ctx.highlight_inside(path).then_some(true);
            let resp = widgets::accordion(ui, header, path).default_open(true).open(open).show(ui, |ui| {
                if let Some(d) = &description {
                    widgets::hint(ui, d);
                }
                object_list(ui, ctx, path, items);
            });
            ctx.take_highlight(path, &resp.header_response);
        }
        Kind::Object { .. } => {
            let open = ctx.highlight_inside(path).then_some(true);
            let header = widgets::accordion(ui, header, path).default_open(path.len() <= 2).open(open);
            // A nested table is a group with its title as legend (Scry's `fieldset.nested`).
            let resp = widgets::group(ui, |ui| {
                header.show(ui, |ui| {
                    if let Some(d) = help.or(description.as_deref()) {
                        widgets::hint(ui, d);
                    }
                    ui.horizontal(|ui| {
                        widgets::status(ui, ctx, path);
                    });
                    section(ui, ctx, path, &[]);
                })
            })
            .inner;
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

/// A collapsible section on a card (a list element) with `menu` (a "⋯" menu, drawn right of the
/// title) in its header; it opens when the highlight is inside `path`. Returns what `menu`
/// returned.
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
    widgets::card(ui, |ui| {
        let mut chosen = None;
        let mut title_clicked = false;
        // The header of an accordion: its arrow and title (`widgets::accordion`).
        let header = ui.horizontal(|ui| {
            state.show_toggle_button(ui, super::theme::paint_accordion_chevron);
            let title = widgets::accordion_title(ui, title);
            let resp = ui.add(egui::Label::new(title).sense(egui::Sense::click()));
            title_clicked = resp.clicked();
            ctx.take_highlight(path, &resp);
            // The actions at the right end of the header (Scry's card head).
            let actions = egui::Layout::right_to_left(egui::Align::Center);
            chosen = Some(ui.with_layout(actions, |ui| menu(ui, ctx)).inner);
        });
        // A click on the title opens and closes the section, like the arrow.
        if title_clicked {
            state.toggle(ui);
        }
        state.show_body_indented(&header.response, ui, |ui| body(ui, ctx));
        chosen.unwrap_or_default()
    })
    .inner
}

/// A list of tables: each element is a collapsible section with a "⋯" menu (move, remove).
pub(crate) fn object_list(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath, items: Node<'_>) {
    let own = ctx.doc.own_items(path);
    let len = own.len();
    let locked = ctx.locked(path);
    for (i, element) in own.iter().enumerate() {
        let p = path.index(i);
        let mut title = RichText::new(element_title(element, i));
        title = widgets::marked(title, ctx.doc.worst_under(&p));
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
        if icons::button(ui, true, Symbol::Plus, s::ADD, false).clicked() {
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
                |ui, ctx| {
                    // A custom layout starts with the choice of columns or rows.
                    if super::custom_layout::is_layout(&p) {
                        super::custom_layout::body(ui, ctx, &p);
                    } else {
                        section(ui, ctx, &p, &[]);
                    }
                },
            );
            if remove {
                ctx.reset(&p);
            }
        }
    }
    if ctx.locked(path) {
        return;
    }
    // Names the system knows for the new entry (packages, applications), if any.
    let suggested = choices::key_source_for(path).map(|source| choices::choices(source, path, &ctx.known()));
    ui.horizontal(|ui| {
        let name = ctx.state.new_keys.entry(path.clone()).or_default();
        ui.add(widgets::field(name).hint_text(new_entry_hint(path)).desired_width(180.0));
        if let Some(found) = &suggested
            && let Some(Value::String(picked)) = widgets::suggestions(ui, (path, "keys"), found)
        {
            *name = picked;
        }
        let name = name.trim().to_owned();
        // Also an existing key combination in another spelling (binding tables).
        let exists = entries.contains(&name) || (!name.is_empty() && ctx.value(&path.key(name.clone())).is_some());
        if icons::button(ui, !name.is_empty() && !exists, Symbol::Plus, s::ADD, false).clicked() {
            let v = extra.default_value().unwrap_or_else(|| Value::Table(toml::Table::new()));
            ctx.set(&path.key(name), v);
            ctx.state.new_keys.remove(path);
        }
    });
}

/// What the name field of a new entry of the map at `path` asks for (key patterns as in
/// [`choices::SOURCES`]).
const NEW_ENTRY_HINTS: &[(&str, &str)] = &[
    ("layouts", "layout name, e.g. wide"),
    ("bar.widgets", "widget name, e.g. clock2"),
    ("wallpaper.scenes", "scene name, e.g. lake"),
    ("wallpaper.params", "package name"),
    ("hotkeys.modes", "mode name, e.g. resize"),
    ("hotkeys.bindings.*.apps", "application.exe"),
    ("hotkeys.modes.*.bindings.*.apps", "application.exe"),
    ("bar.widgets.*.icons", "state, e.g. bsp"),
];

/// The hint of the name field of a new entry of the map at `path`.
pub(crate) fn new_entry_hint(path: &KeyPath) -> &'static str {
    NEW_ENTRY_HINTS.iter().find(|(pattern, _)| path.fits(pattern)).map_or("new entry name", |(_, hint)| *hint)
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

/// The fields of the table at `path` that are set although they do not apply to it
/// ([`choices::unused_fields`]), with the reason and **Remove**, for pages with their own layout
/// (the inspector of the RGB device layout).
pub(crate) fn unused_set_fields(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath) {
    let unused = choices::unused_fields(path, ctx.doc.effective_value(path));
    let set: Vec<&choices::Unused> = unused.iter().filter(|u| is_set(ctx, &path.key(u.key))).collect();
    unused_fields(ui, ctx, path, &set);
}

/// Whether a value is set by a file (the user's, the machine defaults or the policy), not only
/// Tessera's built-in default: a default of a field that does not apply (`[rgb] effect` with
/// another source) is not listed as set.
fn is_set(ctx: &Ctx<'_>, path: &KeyPath) -> bool {
    ctx.value(path).is_some() && ctx.doc.source(path) != crate::document::Source::Builtin
}

/// Every top level section of the configuration (the "All settings" page).
pub(crate) fn everything(ui: &mut Ui, ctx: &mut Ctx<'_>, sections: &[String]) {
    for name in sections {
        let p = KeyPath::root().key(name.clone());
        let worst = ctx.doc.worst_under(&p);
        let title = widgets::marked(RichText::new(humanize(name)), worst);
        let open = ctx.highlight_inside(&p).then_some(true);
        widgets::accordion(ui, title, ("all", name)).open(open).show(ui, |ui| {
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
    #![allow(clippy::unwrap_used)]

    use serde_json::Value as Json;

    use super::*;
    use crate::backend::config::schema_json;
    use crate::document::Document;
    use crate::schema::Schema;
    use crate::ui::test_support::{doc, render, show, shows};
    use crate::ui::widgets::{Live, UiState};

    /// A choice that is not set shows "Default (x)" with the value Tessera uses (Scry), and the
    /// set value once it is set.
    #[test]
    fn unset_choices_show_the_default() {
        let live = Live::default();
        let mut state = UiState::default();
        let bar = KeyPath::parse("bar");
        let mut d = doc("");
        let texts = render(&mut d, &mut state, &live, |ui, ctx| fields(ui, ctx, &bar, &["position"]));
        assert!(shows(&texts, "Default (top)"), "{texts:?}");
        let mut d = doc("[bar]\nposition = \"bottom\"\n");
        let texts = render(&mut d, &mut state, &live, |ui, ctx| fields(ui, ctx, &bar, &["position"]));
        assert!(shows(&texts, "bottom") && !texts.iter().any(|t| t.starts_with(s::DEFAULT_LABEL)), "{texts:?}");
        // P6v10-N7: a choice whose label says "(default)" is not "Default (1080 px (default))".
        assert_eq!(default_text("1080 px (default)"), "Default (1080 px)");
        let wallpaper = KeyPath::parse("wallpaper");
        let mut d = doc("");
        let texts = render(&mut d, &mut state, &live, |ui, ctx| fields(ui, ctx, &wallpaper, &["max_render_height"]));
        assert!(shows(&texts, "Default (1080 px)"), "{texts:?}");
    }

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

    /// The places of the JSON schema whose value is one of listed values (an enumeration, a
    /// constant, or a union with such or true/false alternatives), as concrete paths (`[0]` for
    /// list elements, `x` for map keys), found without the settings' schema reader.
    fn listed_value_paths(root: &Json) -> Vec<String> {
        fn resolve<'a>(root: &'a Json, mut v: &'a Json) -> &'a Json {
            for _ in 0..16 {
                let Some(name) = v.get("$ref").and_then(Json::as_str).and_then(|r| r.strip_prefix("#/$defs/")) else {
                    break;
                };
                match root.get("$defs").and_then(|d| d.get(name)) {
                    Some(next) => v = next,
                    None => break,
                }
            }
            v
        }
        fn alternatives<'a>(root: &'a Json, v: &'a Json) -> Vec<&'a Json> {
            let v = resolve(root, v);
            match v.get("anyOf").or_else(|| v.get("oneOf")).and_then(Json::as_array) {
                Some(alts) => alts.iter().flat_map(|a| alternatives(root, a)).collect(),
                None => vec![v],
            }
        }
        fn is_null(v: &Json) -> bool {
            v.get("type").and_then(Json::as_str) == Some("null")
        }
        fn listed(v: &Json) -> bool {
            v.get("enum").is_some() || v.get("const").is_some()
        }
        fn walk(root: &Json, v: &Json, path: &str, depth: usize, out: &mut Vec<String>) {
            if depth > 8 {
                return;
            }
            let alts: Vec<&Json> = alternatives(root, v).into_iter().filter(|a| !is_null(a)).collect();
            let shape = |a: &Json| -> Option<String> {
                match a.get("type") {
                    Some(Json::String(t)) => Some(t.clone()),
                    Some(Json::Array(ts)) => {
                        ts.iter().filter_map(Json::as_str).find(|t| *t != "null").map(str::to_owned)
                    }
                    _ if a.get("properties").is_some() => Some("object".into()),
                    _ => None,
                }
            };
            let several = alts.len() > 1;
            if alts.iter().any(|a| listed(a))
                || (several && alts.iter().any(|a| shape(a).as_deref() == Some("boolean")))
            {
                out.push(path.to_owned());
            }
            for a in alts {
                match shape(a).as_deref() {
                    Some("object") => {
                        for (k, p) in a.get("properties").and_then(Json::as_object).into_iter().flatten() {
                            let child = if path.is_empty() { k.clone() } else { format!("{path}.{k}") };
                            walk(root, p, &child, depth + 1, out);
                        }
                        if let Some(extra) = a.get("additionalProperties").filter(|x| x.is_object()) {
                            walk(root, extra, &format!("{path}.x"), depth + 1, out);
                        }
                    }
                    Some("array") => {
                        if let Some(items) = a.get("items") {
                            walk(root, items, &format!("{path}[0]"), depth + 1, out);
                        }
                    }
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        walk(root, root, "", 0, &mut out);
        out.dedup();
        out
    }

    /// Every value of the schema with listed values is a choice, never a text field: the test
    /// runs over all keys of the schema and asks which editor the generic editor picks.
    #[test]
    fn listed_values_are_never_text_fields() {
        let json = schema_json();
        let schema = Schema::new(json.clone());
        let paths = listed_value_paths(&json);
        assert!(paths.len() > 40, "the walk finds the enumerations: {paths:?}");
        for expected in
            ["general.window_hiding", "wallpaper.span", "bar.widgets.x.font_weight", "rgb.devices[0].backend"]
        {
            assert!(paths.iter().any(|p| p == expected), "{expected} in {paths:?}");
        }
        for path in &paths {
            let kp = KeyPath::parse(path);
            let node = schema.node_at(&kp, None).unwrap_or_else(|| panic!("{path} is in the schema"));
            let editor = editor_for(node, &kp);
            let ok = match &editor {
                Editor::Choice(spec) => {
                    has_fixed_values(spec.node.non_null())
                        || matches!(spec.node.non_null().kind(), Kind::Union(alts) if alts.iter().any(|a| has_fixed_values(*a)))
                }
                Editor::Bool | Editor::Tristate | Editor::Monitors(_) => true,
                // The package's manifest says what the parameter is (a number, a colour, …).
                Editor::Param => kp.to_string().contains("params"),
                _ => false,
            };
            assert!(ok, "{path}: {editor:?}");
        }
    }

    fn editor_at(schema: &Schema, path: &str) -> String {
        let kp = KeyPath::parse(path);
        let node = schema.node_at(&kp, None).unwrap();
        match editor_for(node, &kp) {
            Editor::Choice(c) => {
                let other = match c.other {
                    None => "closed",
                    Some(Other::Text) => "text",
                    Some(Other::Integer { .. }) => "integer",
                    Some(Other::Union(_)) => "union",
                };
                let optional = if c.optional { " optional" } else { "" };
                format!("choice {other}{optional} {:?}", c.source)
            }
            Editor::Optional(inner, _) => format!("optional {:?}", inner),
            other => format!("{other:?}").split([' ', '(', '{']).next().unwrap_or_default().to_owned(),
        }
    }

    /// The editor of typical fields: enumerations, unions with listed values, option sources and
    /// free text.
    #[test]
    fn editors_of_typical_fields() {
        let schema = Schema::new(schema_json());
        let at = |p: &str| editor_at(&schema, p);
        assert_eq!(at("general.window_hiding"), "choice closed None");
        assert_eq!(at("layout.default"), "choice closed None");
        assert_eq!(at("rules[0].action"), "choice closed optional None");
        assert_eq!(at("wallpaper.span"), "choice closed None", "\"desktop\", \"monitor\", true, false");
        assert_eq!(at("wallpaper.monitors[0].span"), "choice closed optional None");
        assert_eq!(at("bar.widgets.x.font_weight"), "choice union optional None", "a name or 1–1000");
        assert_eq!(at("wallpaper.widgets[0].direction"), "choice union None", "a direction or an angle");
        assert_eq!(at("bar.monitors"), "Monitors", "all, primary or a list: the monitor list editor");
        assert_eq!(at("wallpaper.widgets[0].monitors"), "Monitors");
        assert_eq!(at("bar.monitors[0]"), "choice union Some(Monitors)");
        assert_eq!(at("bar.widgets.x.menu[0]"), "choice union None", "a power action or a table");
        assert_eq!(at("bar.widgets.x.on_click"), "choice union optional None", "a bar action or commands");
        assert_eq!(at("rules[0].monitor"), "choice union optional Some(Monitors)");
        assert_eq!(at("rules[0].workspace"), "choice union optional Some(Workspaces)");
        assert_eq!(at("rules[0].stack"), "choice text optional Some(StackGroups)");
        assert_eq!(at("wallpaper.default"), "choice text Some(Wallpapers)");
        assert_eq!(at("wallpaper.schedule[0].playlist[0]"), "choice text Some(Wallpapers)");
        assert_eq!(at("wallpaper.scenes.x.background"), "choice union Some(WallpaperPackages)");
        assert_eq!(at("rgb.effect"), "choice text Some(Effects)");
        assert_eq!(at("rgb.sample_monitor"), "choice integer Some(MonitorIndex)");
        assert_eq!(at("wallpaper.schedule[0].monitor"), "choice integer optional Some(MonitorIndex)");
        assert_eq!(at("rgb.devices[0].zone"), "choice text optional Some(RgbZone)");
        assert_eq!(at("rgb.devices[0].match"), "choice text optional Some(RgbMatch)");
        assert_eq!(at("bar.left[0]"), "choice text Some(BarWidgets)");
        assert_eq!(at("monitors[0].match.id"), "choice text optional Some(MonitorIds)");
        assert_eq!(at("bar.font_family"), "choice text Some(Fonts)");
        assert_eq!(at("community_rules.url"), "Text");
        assert_eq!(at("rules[0].name"), "optional Text");
        assert_eq!(at("rgb.devices[0].led_count"), "optional Integer { min: Some(1), max: Some(10000) }");
        assert_eq!(at("border.colors.single"), "Color");
        assert_eq!(at("rules[0].exe"), "Matcher");
        assert_eq!(at("hotkeys.bindings.x"), "Actions");
        assert_eq!(at("scratchpad.width"), "Length");
        assert_eq!(at("general.focus_follows_mouse"), "Bool");
        assert_eq!(at("rules[0].follow"), "Tristate");
        assert_eq!(at("rgb.effect_params.x"), "Param", "the package's declaration");
        assert_eq!(at("wallpaper.scenes.x.params.x"), "Param");
        assert_eq!(at("wallpaper.max_render_height"), "choice integer Some(RenderHeights)");
        assert_eq!(at("wallpaper.schedule[0].from"), "choice text optional Some(TimesOfDay)");
    }

    const RGB: &str = "[rgb]\nenabled = true\n\
        [[rgb.devices]]\nname = \"cooler\"\nbackend = \"corsair-hydro\"\nhost = \"10.0.0.2\"\nrazer_device = \"mouse\"\n\
        [[rgb.devices]]\nname = \"board\"\nbackend = \"gigabyte-fusion2\"\nzone = \"d_led1\"\nled_count = 30\n\
        [[rgb.devices]]\nname = \"ram\"\nbackend = \"openrgb\"\nmatch = \"Trident Z Neo #2\"\ncolumns = 4\n";

    /// An RGB device shows the fields of its backend; set fields of other backends stay in the
    /// file (until removed) and rendering changes nothing.
    #[test]
    fn rgb_devices_show_the_fields_of_their_backend() {
        let mut d = doc(RGB);
        let mut state = UiState::default();
        let live = Live::default();
        let keys = |d: &mut Document, i: usize| {
            let mut state = UiState::default();
            let live = Live::default();
            let ctx = Ctx { doc: d, state: &mut state, live: &live };
            section_keys(&ctx, &KeyPath::parse(&format!("rgb.devices[{i}]")), &[])
        };
        let cooler = keys(&mut d, 0);
        assert!(cooler.iter().any(|k| k == "match") && cooler.iter().any(|k| k == "brightness"));
        for hidden in ["host", "port", "token", "razer_device", "zone", "led_count", "layout_file", "columns"] {
            assert!(!cooler.iter().any(|k| k == hidden), "{hidden}: {cooler:?}");
        }
        let board = keys(&mut d, 1);
        assert!(board.iter().any(|k| k == "zone") && board.iter().any(|k| k == "led_count"));
        assert!(!board.iter().any(|k| k == "host"));
        let ram = keys(&mut d, 2);
        assert!(
            ram.iter().any(|k| k == "host") && ram.iter().any(|k| k == "zone") && !ram.iter().any(|k| k == "token")
        );
        show(&mut d, &mut state, &live, super::super::fx::rgb);
        for i in 0..3 {
            show(&mut d, &mut state, &live, |ui, ctx| {
                section(ui, ctx, &KeyPath::parse(&format!("rgb.devices[{i}]")), &[])
            });
        }
        assert!(!d.is_dirty(), "rendering changes nothing");
        assert_eq!(d.user_value(&KeyPath::parse("rgb.devices[0].host")).and_then(Value::as_str), Some("10.0.0.2"));
        assert_eq!(d.user_value(&KeyPath::parse("rgb.devices[1].zone")).and_then(Value::as_str), Some("d_led1"));
    }

    /// Choice fields render with and without the data of their sources, with values that are not
    /// listed, and with "Other value…" picked; rendering changes nothing.
    #[test]
    fn choices_render_with_and_without_data() {
        let text = format!(
            "{RGB}[wallpaper]\ndefault = \"not-installed\"\nspan = \"desktop\"\n[[wallpaper.monitors]]\nmonitor = 7\n\
             [[rules]]\nexe = \"a.exe\"\nmonitor = \"left\"\nworkspace = 3\n[bar]\nmonitors = [0, \"primary\"]\n\
             [bar.widgets.clock]\nfont_weight = 650\n[[wallpaper.widgets]]\nkind = \"audio-trace\"\ndirection = 45.0\n"
        );
        let mut d = doc(&text);
        let snapshot = tessera_core::StateSnapshot::default();
        let rgb = crate::device_layout::Fetched {
            live: Ok(crate::device_layout::LiveData::default()),
            local_monitors: Vec::new(),
        };
        let lives = [
            Live::default(),
            Live {
                snapshot: Some(snapshot),
                packages_loaded: true,
                rgb: Some(rgb),
                usb_devices: Some(Vec::new()),
                ..Live::default()
            },
        ];
        for live in &lives {
            for typing in [false, true] {
                let mut state = UiState::default();
                if typing {
                    for p in ["wallpaper.default", "rules[0].monitor", "rgb.sample_monitor", "rgb.devices[1].zone"] {
                        state.custom_values.insert(KeyPath::parse(p));
                    }
                }
                show(&mut d, &mut state, live, super::super::pages::all);
            }
        }
        assert!(!d.is_dirty(), "rendering changes nothing");
    }

    /// A number outside its range is shown as it is: egui's drag value would clamp it, and so
    /// change the file just by showing it.
    #[test]
    fn values_out_of_range_are_not_clamped_by_showing_them() {
        let mut d = doc("[transparency]\nalpha = 300\n[rgb]\nbrightness = 3.0\n");
        let mut state = UiState::default();
        let live = Live::default();
        show(&mut d, &mut state, &live, super::super::pages::appearance);
        show(&mut d, &mut state, &live, super::super::pages::all);
        assert!(!d.is_dirty(), "the values stay as they are");
        assert_eq!(d.user_value(&KeyPath::parse("transparency.alpha")).and_then(Value::as_integer), Some(300));
    }

    /// B22, B23: the name field of a new map entry says what it names; a list of fixed values
    /// (the options of a rule) offers only the values it does not contain yet.
    #[test]
    fn new_entries_and_lists_of_fixed_values() {
        assert_eq!(new_entry_hint(&KeyPath::parse("layouts")), "layout name, e.g. wide");
        assert_eq!(new_entry_hint(&KeyPath::parse("hotkeys.bindings.\"alt+p\".apps")), "application.exe");
        assert_eq!(new_entry_hint(&KeyPath::parse("wallpaper.scenes.lake.params")), "new entry name");
        let mut d = doc("[[rules]]\nexe = \"a.exe\"\noptions = [\"slow-start\"]\n[[rules]]\nexe = \"b.exe\"\n");
        let mut state = UiState::default();
        let live = Live::default();
        let schema = d.schema_arc();
        let items = schema.node_at(&KeyPath::parse("rules[0].options[0]"), None).unwrap();
        let free = |d: &mut Document, state: &mut UiState, i: usize| -> Vec<Value> {
            let ctx = Ctx { doc: d, state, live: &live };
            unchosen_values(&ctx, &KeyPath::parse(&format!("rules[{i}].options")), items)
                .unwrap()
                .into_iter()
                .map(|c| c.value)
                .collect()
        };
        let all = free(&mut d, &mut state, 1);
        assert!(all.contains(&Value::String("slow-start".into())) && all.len() > 1, "{all:?}");
        let rest = free(&mut d, &mut state, 0);
        assert_eq!(rest.len(), all.len() - 1);
        assert!(!rest.contains(&Value::String("slow-start".into())), "chosen already");
        let cycle = schema.node_at(&KeyPath::parse("layout.cycle[0]"), None).unwrap();
        let ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
        assert!(unchosen_values(&ctx, &KeyPath::parse("layout.cycle"), cycle).is_none(), "open: custom layouts");
        show(&mut d, &mut state, &live, |ui, ctx| section(ui, ctx, &KeyPath::parse("rules[0]"), &[]));
        assert!(!d.is_dirty());
    }

    /// The lists of tables of the schema (paths with `[0]` for elements and `x` for map keys) and
    /// the node of their elements.
    fn lists_of_tables<'a>(node: Node<'a>, path: &KeyPath, depth: usize, out: &mut Vec<(KeyPath, Node<'a>)>) {
        if depth > 8 || node.type_name().is_some_and(|t| matches!(t, "Matcher" | "Color" | "Actions" | "Binding")) {
            return;
        }
        match node.kind() {
            Kind::Optional(inner) => lists_of_tables(inner, path, depth + 1, out),
            Kind::Object { fields, extra, .. } => {
                for (name, child) in fields {
                    lists_of_tables(child, &path.key(name), depth + 1, out);
                }
                if let Some(extra) = extra {
                    lists_of_tables(extra, &path.key("x"), depth + 1, out);
                }
            }
            Kind::Array(items) if matches!(items.non_null().kind(), Kind::Object { .. }) => {
                out.push((path.clone(), items));
                lists_of_tables(items, &path.index(0), depth + 1, out);
            }
            _ => {}
        }
    }

    /// The value at the level of `node` for a file with one minimal element (its required keys)
    /// in the list at the end of `rest`, with minimal tables and elements on the way.
    fn minimal(node: Node<'_>, rest: &[Seg]) -> Option<Value> {
        let Some((seg, rest)) = rest.split_first() else {
            let Kind::Array(items) = node.non_null().kind() else { return None };
            return Some(Value::Array(vec![items.non_null().default_value()?]));
        };
        let child = node.child(seg, None)?;
        match seg {
            Seg::Key(k) => {
                let mut table = node.non_null().default_value()?.as_table().cloned().unwrap_or_default();
                table.insert(k.clone(), minimal(child, rest)?);
                Some(Value::Table(table))
            }
            Seg::Index(_) => Some(Value::Array(vec![minimal(child, rest)?])),
        }
    }

    /// P6v9-N1: a number of a list element that is not set (list elements have no defaults below
    /// them) shows the value Tessera uses for it: the schema's default, or else the value the
    /// configuration reads for a minimal element (such keys are left out of the file when they
    /// are 0, e.g. `rotation`), never an end of its range. Over every list of the schema.
    #[test]
    fn unset_numbers_show_the_value_tessera_uses() {
        let schema = Schema::new(schema_json());
        let mut lists = Vec::new();
        lists_of_tables(schema.root(), &KeyPath::root(), 0, &mut lists);
        assert!(lists.len() > 8, "{:?}", lists.iter().map(|(p, _)| p.to_string()).collect::<Vec<_>>());
        let (mut checked, mut read_lists) = (Vec::new(), 0);
        for (list, items) in &lists {
            let Some(Value::Table(file)) = minimal(schema.root(), list.segments()) else { continue };
            let Ok(cfg) = Value::Table(file.clone()).try_into::<tessera_config::Config>() else { continue };
            read_lists += 1;
            let written = toml::Table::try_from(cfg).unwrap();
            let Kind::Object { fields, .. } = items.non_null().kind() else { continue };
            for (name, node) in fields {
                let element = list.index(0).key(name);
                let shown = match node.kind() {
                    Kind::Integer { min, max } => {
                        node.default().and_then(Json::as_f64).unwrap_or_else(|| unset_integer(min, max) as f64)
                    }
                    Kind::Number { min, max } => {
                        node.default().and_then(Json::as_f64).unwrap_or_else(|| unset_number(min, max))
                    }
                    _ => continue,
                };
                if value::get(&file, &element).is_some() {
                    continue; // A required key of the minimal element: set.
                }
                let read = value::get(&written, &element).and_then(value::as_f64).unwrap_or(0.0);
                assert!((shown - read).abs() < 1e-6, "{element}: shown {shown}, Tessera uses {read}");
                checked.push(element.to_string());
            }
        }
        assert!(read_lists > 6 && checked.len() > 15, "{read_lists} lists, {checked:?}");
        assert!(checked.iter().any(|p| p == "rgb.devices[0].rotation"), "{checked:?}");
        assert_eq!((unset_integer(Some(-360), Some(360)), unset_integer(Some(16), Some(200))), (0, 16));
        assert_eq!((unset_number(Some(-360.0), Some(360.0)), unset_number(None, Some(-1.0))), (0.0, -1.0));
    }

    /// Labels registered for the elements of a list apply to every element; keys with
    /// abbreviations read naturally.
    #[test]
    fn labels_of_list_elements() {
        let label = |p: &str| label_of(&KeyPath::parse(p));
        assert_eq!(label("rgb.devices[2].led_count"), "LED count");
        assert_eq!(label("general.float_non_resizable"), "Float windows of fixed size");
        assert_eq!(label("hotkeys.modes.resize.oneshot"), "Leave after one command", "a map entry (<name>)");
        assert_eq!(label("hotkeys.modes.resize[0]"), "#1");
        assert_eq!(label("rgb.devices[1].nope"), "Nope");
        // Every registered key is found by a path of its form.
        for (key, text, _) in s::SETTINGS {
            let path = key.replace("[]", "[0]").replace("<name>", "x");
            assert_eq!(label(&path), *text, "{key}");
        }
    }

    /// An unset choice ("Default (top)") is drawn in the weak colour, a set one in the normal
    /// colour; a nested table folds under an accordion title in the size of section titles.
    #[test]
    fn unset_choices_are_weak_and_tables_are_accordions() {
        use crate::ui::test_support::{drawn_color, drawn_texts, frame, shapes, themed};
        let theme = egui::Theme::Dark;
        let p = crate::ui::theme::of(theme);
        let egui_ctx = themed(theme);
        let draw = |text: &str| {
            let mut d = doc(text);
            let mut state = UiState::default();
            let live = Live::default();
            let mut out = None;
            for _ in 0..3 {
                out = Some(frame(&egui_ctx, Vec::new(), |ui| {
                    let mut ctx = Ctx { doc: &mut d, state: &mut state, live: &live };
                    fields(ui, &mut ctx, &KeyPath::parse("bar"), &["position"]);
                    section(ui, &mut ctx, &KeyPath::parse("border"), &[]);
                }));
            }
            out.unwrap()
        };
        let color_of = |out: &egui::FullOutput, text: &str| {
            let texts = drawn_texts(out);
            texts.iter().find(|(t, _, _)| t == text).map(|(_, c, _)| *c).unwrap_or_else(|| panic!("{text}: {texts:?}"))
        };
        let unset = draw("");
        assert_eq!(color_of(&unset, "Default (top)"), p.unset);
        assert_eq!(color_of(&draw("[bar]\nposition = \"bottom\"\n"), "bottom"), p.widget_text);
        let title = shapes(&unset).into_iter().find_map(|s| match s {
            egui::Shape::Text(t) if t.galley.text() == "Colors" => Some(t),
            _ => None,
        });
        let title = title.unwrap();
        let size = title.galley.job.sections[0].format.font_id.size;
        assert_eq!(size, crate::ui::theme::ACCORDION_SIZE, "an accordion title");
        assert_eq!(drawn_color(&title), p.text);
    }
    /// Every default the settings can show as an unset value names none of the programs the
    /// import supports: the download address of the community rules (whose default names one)
    /// is shown as "the community list", in an empty field.
    #[test]
    fn defaults_name_no_other_program() {
        fn strings(v: &Value, path: &KeyPath, out: &mut Vec<(KeyPath, String)>) {
            match v {
                Value::String(t) => out.push((path.clone(), t.clone())),
                Value::Table(t) => t.iter().for_each(|(k, x)| strings(x, &path.key(k), out)),
                Value::Array(a) => a.iter().enumerate().for_each(|(i, x)| strings(x, &path.index(i), out)),
                _ => {}
            }
        }
        fn json_defaults(v: &Json, out: &mut Vec<String>) {
            match v {
                Json::Object(m) => {
                    for (k, x) in m {
                        if k == "default" {
                            let mut found = Vec::new();
                            collect(x, &mut found);
                            out.extend(found);
                        } else {
                            json_defaults(x, out);
                        }
                    }
                }
                Json::Array(a) => a.iter().for_each(|x| json_defaults(x, out)),
                _ => {}
            }
        }
        fn collect(v: &Json, out: &mut Vec<String>) {
            match v {
                Json::String(t) => out.push(t.clone()),
                Json::Object(m) => m.values().for_each(|x| collect(x, out)),
                Json::Array(a) => a.iter().for_each(|x| collect(x, out)),
                _ => {}
            }
        }
        let url = KeyPath::parse("community_rules.url");
        let mut builtin = Vec::new();
        strings(&Value::Table(crate::backend::config::builtin_defaults()), &KeyPath::root(), &mut builtin);
        assert!(builtin.iter().any(|(p, v)| *p == url && s::names_other_programs(v)), "the case this covers");
        for (path, value) in &builtin {
            let shown = unset_display(path, value).unwrap_or(value);
            assert!(!s::names_other_programs(shown), "{path}: {shown}");
        }
        let mut schema = Vec::new();
        json_defaults(&schema_json(), &mut schema);
        for value in &schema {
            let shown = unset_display(&url, value).unwrap_or(value);
            assert!(!s::names_other_programs(shown), "{shown}");
        }
        assert_eq!(unset_display(&url, &builtin.iter().find(|(p, _)| *p == url).unwrap().1), Some(s::COMMUNITY_LIST));
        assert_eq!(unset_display(&url, "https://example.org/rules.json"), None, "an address of the user's is shown");

        // As the field shows it: an empty field with the neutral hint while it is not set.
        let live = Live::default();
        let mut state = UiState::default();
        let community = KeyPath::parse("community_rules");
        let mut d = doc("");
        let texts = render(&mut d, &mut state, &live, |ui, ctx| fields(ui, ctx, &community, &["url"]));
        assert!(shows(&texts, s::COMMUNITY_LIST), "{texts:?}");
        assert!(texts.iter().all(|t| !s::names_other_programs(t)), "{texts:?}");
        let mut d = doc("[community_rules]\nurl = \"https://example.org/rules.json\"\n");
        let texts = render(&mut d, &mut state, &live, |ui, ctx| fields(ui, ctx, &community, &["url"]));
        assert!(shows(&texts, "https://example.org/rules.json"), "{texts:?}");
    }
}
