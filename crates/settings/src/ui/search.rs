//! The search box of the sidebar: finds the pages and the settings of every page by their label,
//! their key in the file and their description, and jumps to them.

use eframe::egui::{self, RichText, Ui};

use crate::keypath::KeyPath;
use crate::schema::{Kind, Node, Schema};
use crate::strings::{self as s, humanize};

use super::pages::{self, Page};
use super::widgets::UiState;

/// How deep the search looks into tables and lists.
const MAX_DEPTH: usize = 6;

/// How many matches the sidebar lists.
pub(crate) const MAX_SHOWN: usize = 40;

/// A page, a section or a setting that the search finds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry {
    /// The label as on the page.
    pub label: String,
    /// The key in the file (empty for a page): `[]` stands for any element of a list, `<name>`
    /// for any entry of a table whose names you choose.
    pub key: String,
    /// The description of the schema and the help line.
    pub description: String,
    /// The page that edits it.
    pub page: Page,
    /// Where the page scrolls to: the setting, or the list or table that contains it.
    pub target: KeyPath,
}

/// Everything the search can find: the pages, then every key of the schema.
pub(crate) fn index(schema: &Schema) -> Vec<Entry> {
    let mut out: Vec<Entry> = Page::ALL
        .iter()
        .map(|p| Entry {
            label: p.title().to_owned(),
            key: String::new(),
            description: p.keywords().to_owned(),
            page: *p,
            target: KeyPath::root(),
        })
        .collect();
    if let Kind::Object { fields, .. } = schema.root().kind() {
        for (name, node) in fields {
            let path = KeyPath::root().key(name);
            // A section that is a page of its own is found as that page.
            let own_page = matches!(Page::for_path(&path).sections(), [only] if *only == name);
            walk(&mut out, node, &path, name, &path, 0, !own_page);
        }
    }
    out
}

/// Adds `node` (at `path`, written `key`, shown by scrolling to `target`) and what it contains.
fn walk(out: &mut Vec<Entry>, node: Node<'_>, path: &KeyPath, key: &str, target: &KeyPath, depth: usize, add: bool) {
    let node = node.non_null();
    if add {
        let help = s::setting_text(key).map(|(_, help)| help).unwrap_or_default();
        out.push(Entry {
            label: label(path, key),
            key: key.to_owned(),
            description: format!("{} {help}", node.description().unwrap_or_default()),
            page: Page::for_path(path),
            target: target.clone(),
        });
    }
    if depth >= MAX_DEPTH {
        return;
    }
    // Inside lists and tables with chosen names, the page scrolls to the list or table.
    let concrete = target == path;
    let child_target = |child: &KeyPath| if concrete { child.clone() } else { target.clone() };
    match node.kind() {
        Kind::Object { fields, extra, .. } => {
            for (name, child) in fields {
                let p = path.key(name);
                walk(out, child, &p, &format!("{key}.{name}"), &child_target(&p), depth + 1, true);
            }
            if let Some(extra) = extra
                && let Kind::Object { fields, .. } = extra.non_null().kind()
            {
                let entry = path.key("<name>");
                for (name, child) in fields {
                    let p = entry.key(name);
                    walk(out, child, &p, &format!("{key}.<name>.{name}"), target, depth + 1, true);
                }
            }
        }
        Kind::Array(items) => {
            if let Kind::Object { fields, .. } = items.non_null().kind() {
                let element = path.index(0);
                for (name, child) in fields {
                    let p = element.key(name);
                    walk(out, child, &p, &format!("{key}[].{name}"), target, depth + 1, true);
                }
            }
        }
        _ => {}
    }
}

/// The label of a setting as the pages show it.
fn label(path: &KeyPath, key: &str) -> String {
    if let Some((label, _)) = s::setting_text(key) {
        return label.to_owned();
    }
    if path.len() == 1
        && let Some((_, title, _)) = pages::APPEARANCE_SECTIONS.iter().find(|(k, _, _)| *k == key)
    {
        return (*title).to_owned();
    }
    match key {
        "layouts" => "Custom layouts".to_owned(),
        _ => humanize(path.last_key().unwrap_or(key)),
    }
}

/// The entries that match `query`, best first: every word of the query is in the label, the key
/// or the description; matches of the label come before matches of the key, and those before
/// matches of the description.
pub(crate) fn find<'a>(index: &'a [Entry], query: &str) -> Vec<&'a Entry> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return Vec::new();
    }
    let words: Vec<&str> = query.split_whitespace().collect();
    let mut found: Vec<(u8, usize, &Entry)> = index
        .iter()
        .filter_map(|e| {
            let label = e.label.to_lowercase();
            // `focus_follows_mouse` is also found as "follows mouse".
            let key = e.key.to_lowercase();
            let spaced = key.replace(['_', '.', '-'], " ");
            let description = e.description.to_lowercase();
            let all_in = |text: &str| words.iter().all(|w| text.contains(w));
            let rank = if label == query {
                0
            } else if label.starts_with(&query) {
                1
            } else if all_in(&label) {
                2
            } else if key == query || key.ends_with(&format!(".{query}")) || all_in(&key) || all_in(&spaced) {
                3
            } else if words.iter().all(|w| label.contains(w) || spaced.contains(w) || description.contains(w)) {
                4
            } else {
                return None;
            };
            Some((rank, e.key.len(), e))
        })
        .collect();
    found.sort_by_key(|(rank, len, _)| (*rank, *len));
    found.into_iter().map(|(_, _, e)| e).collect()
}

/// The search box and, while it has text, the matches instead of the pages. Returns the entry
/// that was chosen.
pub(crate) fn sidebar(ui: &mut Ui, state: &mut UiState, index: &[Entry]) -> Option<Entry> {
    let mut chosen = None;
    ui.horizontal(|ui| {
        // Room for the margins of the field and the clear button: the sidebar must not grow.
        let width = ui.available_width() - if state.search.is_empty() { 8.0 } else { 40.0 };
        let edit = egui::TextEdit::singleline(&mut state.search).hint_text(s::SEARCH_HINT).desired_width(width);
        let resp = ui.add(edit);
        if std::mem::take(&mut state.focus_search) {
            resp.request_focus();
        }
        let (enter, escape) = ui.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
        if resp.lost_focus() && enter {
            chosen = find(index, &state.search).first().map(|e| (*e).clone());
        }
        if (resp.has_focus() || resp.lost_focus()) && escape {
            state.search.clear();
        }
        if !state.search.is_empty() && ui.small_button("✖").on_hover_text(s::SEARCH_CLEAR).clicked() {
            state.search.clear();
        }
    });
    if state.search.trim().is_empty() {
        return chosen;
    }
    ui.add_space(4.0);
    let found = find(index, &state.search);
    if found.is_empty() {
        ui.label(RichText::new(s::SEARCH_NONE).weak());
    }
    egui::ScrollArea::vertical().id_salt("search-results").show(ui, |ui| {
        for e in found.iter().take(MAX_SHOWN) {
            if result(ui, e).clicked() {
                chosen = Some((*e).clone());
            }
        }
        if found.len() > MAX_SHOWN {
            ui.label(RichText::new(s::SEARCH_MORE).small().weak());
        }
    });
    chosen
}

/// One match: its label, and below it the page and the key (cut to the width of the sidebar).
fn result(ui: &mut Ui, e: &Entry) -> egui::Response {
    let background = ui.painter().add(egui::Shape::Noop);
    let resp = ui
        .scope_builder(egui::UiBuilder::new().sense(egui::Sense::click()), |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(RichText::new(&e.label).strong()).selectable(false).wrap());
            let key = if e.key.is_empty() { "page" } else { &e.key };
            let place = RichText::new(format!("{} · {key}", e.page.title())).small().weak();
            ui.add(egui::Label::new(place).selectable(false).truncate());
        })
        .response;
    if resp.hovered() {
        let fill = ui.visuals().widgets.hovered.weak_bg_fill;
        ui.painter().set(background, egui::epaint::RectShape::filled(resp.rect.expand(2.0), 3.0, fill));
    }
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if e.description.trim().is_empty() { resp } else { resp.on_hover_text(e.description.trim()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index() -> Vec<Entry> {
        super::index(&Schema::new(crate::backend::config::schema_json()))
    }

    fn first<'a>(index: &'a [Entry], query: &str) -> &'a Entry {
        find(index, query).first().copied().unwrap_or_else(|| panic!("nothing found for {query:?}"))
    }

    #[test]
    fn finds_settings_by_label_key_and_description() {
        let index = index();
        // The label of the General page.
        let e = first(&index, "float windows of fixed");
        assert_eq!((e.key.as_str(), e.page), ("general.float_non_resizable", Page::General));
        assert_eq!(e.target, KeyPath::parse("general.float_non_resizable"));
        // The key in the file, also with spaces instead of underscores.
        assert_eq!(first(&index, "resize_delta").key, "general.resize_delta");
        assert_eq!(first(&index, "follows mouse").key, "general.focus_follows_mouse");
        // Words of the description.
        assert!(find(&index, "notification").iter().any(|e| e.key == "general.follow_activation"));
        // A page.
        let e = first(&index, "hotkeys");
        assert_eq!((e.page, e.key.as_str()), (Page::Hotkeys, ""));
        assert_eq!(first(&index, "app rules").page, Page::Rules);
        // Words in any order; labels first.
        let e = first(&index, "height bar");
        assert_eq!((e.key.as_str(), e.page), ("bar.height", Page::Bar));
        // Nothing for nothing.
        assert!(find(&index, "  ").is_empty());
        assert!(find(&index, "xyzzy-not-a-setting").is_empty());
    }

    #[test]
    fn jumps_to_the_page_and_section() {
        let index = index();
        let by_key = |key: &str| index.iter().find(|e| e.key == key).unwrap_or_else(|| panic!("{key} missing"));
        // Sections of a page with several sections are found as sections.
        let e = by_key("transparency");
        assert_eq!((e.label.as_str(), e.page), ("Transparency", Page::Appearance));
        assert_eq!(by_key("layouts").label, "Custom layouts");
        // Elements of lists and entries of named tables: the page scrolls to the list or table.
        let e = by_key("rules[].exe");
        assert_eq!((e.page, e.target.to_string()), (Page::Rules, "rules".to_owned()));
        let e = by_key("wallpaper.scenes.<name>.background");
        assert_eq!((e.page, e.target.to_string()), (Page::Wallpaper, "wallpaper.scenes".to_owned()));
        // Settings edited on another page than their section suggests.
        assert_eq!(by_key("general.default_workspaces").page, Page::Monitors);
        // Every page is there once; a section that is a page of its own is not listed again.
        assert_eq!(index.iter().filter(|e| e.key.is_empty()).count(), Page::ALL.len());
        assert!(!index.iter().any(|e| e.key == "bar"));
        // Every setting with a label of its own is found under that label.
        for (key, label, _) in s::SETTINGS {
            assert_eq!(by_key(key).label, *label);
        }
    }
}
