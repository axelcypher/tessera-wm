//! The search field of the title bar: finds the pages and the settings of every page by their label,
//! their key in the file and their description, and jumps to them.

use eframe::egui::{self, RichText, Ui, pos2};

use crate::keypath::KeyPath;
use crate::schema::{Kind, Node, Schema};
use crate::strings::{self as s, humanize};

use super::icons::{self, Symbol};
use super::pages::{self, Page};
use super::theme;
use super::widgets::{self, UiState};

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
            description: plain(&format!("{} {help}", node.description().unwrap_or_default())),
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

/// A schema description as plain text for the tooltip: no code formatting, and "not set"
/// instead of `None`.
fn plain(text: &str) -> String {
    text.replace("`None`", "not set").replace('`', "").trim().to_owned()
}

/// A word without its plural ending, so that "gaps" also finds "Gap" and "opacities" finds
/// "opacity" (the words are compared as parts of the text).
fn stem(word: &str) -> &str {
    let cut = if word.len() > 4 && word.ends_with("ies") {
        3
    } else if word.len() > 4 && ["sses", "ches", "shes", "xes", "zes"].iter().any(|end| word.ends_with(end)) {
        2
    } else if word.len() > 3 && word.ends_with('s') && !["ss", "us", "is"].iter().any(|end| word.ends_with(end)) {
        1
    } else {
        0
    };
    &word[..word.len() - cut]
}

/// What a setting inside a list or a table with chosen names belongs to ("per monitor", "per
/// workspace", "per scene"), from keys like `monitors[].workspaces[].name`; `None` for a global
/// setting.
pub(crate) fn scope(key: &str) -> Option<String> {
    let end = [key.rfind("[]"), key.rfind(".<name>")].into_iter().flatten().max()?;
    let list = key[..end].rsplit('.').next().unwrap_or_default();
    Some(format!("per {}", stem(&list.replace('_', " "))))
}

/// The entries that match `query`, best first: every word of the query (or the word without its
/// plural ending) is in the label, the key or the description. An exact label or setting name
/// comes first, then labels that start with the query, other matches of the label, matches of
/// the key and matches of the description. Among equal matches, global settings come before
/// settings of list elements (per monitor, per rule).
pub(crate) fn find<'a>(index: &'a [Entry], query: &str) -> Vec<&'a Entry> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return Vec::new();
    }
    let words: Vec<&str> = query.split_whitespace().collect();
    let spaced_query = query.replace(['_', '-'], " ");
    let mut found: Vec<(u8, bool, usize, &Entry)> = index
        .iter()
        .filter_map(|e| {
            let label = e.label.to_lowercase();
            // `focus_follows_mouse` is also found as "follows mouse".
            let key = e.key.to_lowercase();
            let spaced = key.replace(['_', '.', '-'], " ");
            // The name of the setting itself (`workspace_padding` of `layout.workspace_padding`).
            let name = key.rsplit('.').next().unwrap_or_default().replace(['_', '-'], " ");
            let description = e.description.to_lowercase();
            let has = |text: &str, w: &str| text.contains(w) || text.contains(stem(w));
            let all_in = |text: &str| words.iter().all(|w| has(text, w));
            let rank = if label == query || (!name.is_empty() && name == spaced_query) {
                0
            } else if label.starts_with(&query) {
                1
            } else if all_in(&label) {
                2
            } else if key == query || key.ends_with(&format!(".{query}")) || all_in(&key) || all_in(&spaced) {
                3
            } else if words.iter().all(|w| has(&label, w) || has(&spaced, w) || has(&description, w)) {
                4
            } else {
                return None;
            };
            Some((rank, scope(&e.key).is_some(), e.key.len(), e))
        })
        .collect();
    found.sort_by_key(|(rank, nested, len, _)| (*rank, *nested, *len));
    found.into_iter().map(|(_, _, _, e)| e).collect()
}

/// The search field of the title bar and, while it has text, the matches in a list that drops
/// down below it. `crumb` says where an entry is ("Windows › Layout & gaps › Gaps"). Returns the
/// rectangle of the field (part of the interactive title bar) and the entry that was chosen.
pub(crate) fn title_bar(
    ui: &mut Ui,
    state: &mut UiState,
    index: &[Entry],
    crumb: impl Fn(&Entry) -> String,
) -> (egui::Rect, Option<Entry>) {
    let mut chosen = None;
    // Room for the magnifier at the left of the field.
    let mut margin = theme::FIELD_MARGIN;
    #[allow(clippy::cast_possible_truncation)]
    let room = (icons::SIZE_SMALL + theme::GAP_S) as i8;
    margin.left = margin.left.saturating_add(room);
    let edit = widgets::field(&mut state.search)
        .hint_text(widgets::unset_text(s::SEARCH_HINT))
        .margin(margin)
        .desired_width(theme::SEARCH_WIDTH - f32::from(room));
    let resp = ui.add(edit);
    if ui.is_rect_visible(resp.rect) {
        let left = resp.rect.left() + f32::from(theme::FIELD_MARGIN.left);
        let magnifier = egui::Rect::from_min_size(
            pos2(left, resp.rect.center().y - icons::SIZE_SMALL / 2.0),
            egui::Vec2::splat(icons::SIZE_SMALL),
        );
        icons::paint(ui.painter(), magnifier, Symbol::Search, theme::palette().weak);
    }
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
    let popup_id = resp.id.with("results");
    let hovered_before = ui.ctx().memory(|m| m.data.get_temp::<bool>(popup_id)).unwrap_or(false);
    let show = !state.search.trim().is_empty() && (resp.has_focus() || hovered_before) && chosen.is_none();
    if show {
        let width = theme::SEARCH_WIDTH + 160.0;
        let pos = pos2((resp.rect.right() - width).max(4.0), resp.rect.bottom() + theme::GAP_S);
        let area = egui::Area::new(popup_id).order(egui::Order::Foreground).fixed_pos(pos).show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(width);
                let found = find(index, &state.search);
                if found.is_empty() {
                    ui.label(widgets::unset_text(s::SEARCH_NONE));
                }
                egui::ScrollArea::vertical().id_salt("search-results").max_height(420.0).show(ui, |ui| {
                    for e in found.iter().take(MAX_SHOWN) {
                        if result(ui, e, &crumb(e)).clicked() {
                            chosen = Some((*e).clone());
                        }
                    }
                    if found.len() > MAX_SHOWN {
                        ui.label(RichText::new(s::SEARCH_MORE).small().weak());
                    }
                });
            });
        });
        let hovered = area.response.contains_pointer();
        ui.ctx().memory_mut(|m| m.data.insert_temp(popup_id, hovered));
    } else {
        ui.ctx().memory_mut(|m| m.data.insert_temp(popup_id, false));
    }
    if chosen.is_some() {
        state.search.clear();
        ui.ctx().memory_mut(|m| m.data.insert_temp(popup_id, false));
    }
    (resp.rect, chosen)
}

/// One match: its label, and below it where it is and its key.
fn result(ui: &mut Ui, e: &Entry, crumb: &str) -> egui::Response {
    let background = ui.painter().add(egui::Shape::Noop);
    let resp = ui
        .scope_builder(egui::UiBuilder::new().sense(egui::Sense::click()), |ui| {
            ui.set_width(ui.available_width());
            // Settings of list elements say what they belong to: "Workspace padding (per workspace)".
            let mut label = egui::text::LayoutJob::default();
            let (style, align) = (ui.style(), egui::Align::Center);
            RichText::new(&e.label).strong().append_to(&mut label, style, egui::FontSelection::Default, align);
            if let Some(scope) = scope(&e.key) {
                RichText::new(format!(" ({scope})")).weak().append_to(
                    &mut label,
                    style,
                    egui::FontSelection::Default,
                    align,
                );
            }
            ui.add(egui::Label::new(label).selectable(false).wrap());
            let place = if e.key.is_empty() { crumb.to_owned() } else { format!("{crumb} · {}", e.key) };
            ui.add(egui::Label::new(RichText::new(place).small().weak()).selectable(false).truncate());
        })
        .response;
    if resp.hovered() {
        let fill = theme::palette().surface_hover;
        ui.painter().set(background, egui::epaint::RectShape::filled(resp.rect.expand(2.0), 4.0, fill));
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

    /// Every entry jumps to a page, and its target is the entry itself or a list or table that
    /// contains it (so the page can scroll there). From the follow-up review of phase 6.
    #[test]
    fn every_entry_has_a_reachable_target() {
        let index = index();
        assert!(index.len() > 200, "{}", index.len());
        for e in &index {
            if e.key.is_empty() {
                continue;
            }
            let key = KeyPath::parse(&e.key.replace("[]", "").replace(".<name>", ""));
            assert!(key.starts_with(&e.target), "{} jumps to {}", e.key, e.target);
            assert!(!e.label.trim().is_empty(), "{} has no label", e.key);
        }
    }

    /// "gaps" (the word of the page title "Layout & gaps") finds the two gap sizes, whose labels
    /// say "Gap" (P6v4-N2).
    #[test]
    fn search_for_gaps_finds_the_gap_sizes() {
        let index = index();
        let found: Vec<&str> = find(&index, "gaps").iter().map(|e| e.key.as_str()).collect();
        for key in ["layout.container_padding", "layout.workspace_padding"] {
            assert!(found.contains(&key), "'gaps' does not find {key}: {found:?}");
        }
    }

    /// Searching for a key name puts the global setting first, not a per-monitor or per-element
    /// field whose label happens to be derived from the same key (P6v4-N3).
    #[test]
    fn key_search_puts_the_global_setting_first() {
        let index = index();
        let first = find(&index, "workspace padding").first().map(|e| e.key.clone());
        assert_eq!(first.as_deref(), Some("layout.workspace_padding"), "{:?}", find(&index, "workspace padding"));
    }

    /// Typical queries: plurals, words of a section and its settings, global before per element.
    #[test]
    fn typical_queries_find_the_global_setting_first() {
        let index = index();
        assert_eq!(first(&index, "border").key, "border");
        assert_eq!(first(&index, "borders").key, "border");
        assert_eq!(first(&index, "transparency").key, "transparency");
        assert_eq!(first(&index, "container padding").key, "layout.container_padding");
        assert_eq!(first(&index, "padding").key, "bar.padding");
        assert_eq!(first(&index, "startup").page, Page::Daemon);
        assert!(find(&index, "windows").iter().any(|e| e.key == "general.float_override"), "plural of 'window'");
        assert!(find(&index, "opacities").iter().any(|e| e.key.ends_with("layers[].opacity")));
        // Settings of list elements are marked as such; tooltips have no code formatting.
        assert_eq!(scope("monitors[].workspaces[].workspace_padding").as_deref(), Some("per workspace"));
        assert_eq!(scope("monitors[].name").as_deref(), Some("per monitor"));
        assert_eq!(scope("wallpaper.scenes.<name>.background").as_deref(), Some("per scene"));
        assert_eq!(scope("wallpaper.scenes.<name>.layers[].depth").as_deref(), Some("per layer"));
        assert_eq!(scope("layout.workspace_padding"), None);
        assert!(index.iter().all(|e| !e.description.contains('`')), "code formatting in a tooltip");
        assert_eq!(plain("(`None` uses `layout.workspace_padding`)"), "(not set uses layout.workspace_padding)");
        for (word, stemmed) in [("gaps", "gap"), ("opacities", "opacit"), ("boxes", "box"), ("class", "class")] {
            assert_eq!(stem(word), stemmed);
        }
        assert_eq!((stem("axis"), stem("status"), stem("bus")), ("axis", "status", "bus"));
    }

    /// No entry of the search names the programs the import supports: the schema descriptions
    /// it shows are in the neutral wording (`schema_json`), and the community rules are found by
    /// what they are.
    #[test]
    fn entries_name_no_other_program() {
        let index = index();
        for e in &index {
            assert!(!s::names_other_programs(&e.label) && !s::names_other_programs(&e.description), "{e:?}");
        }
        let e = first(&index, "unusual windows");
        assert!(e.key.starts_with("community_rules"), "{e:?}");
    }
}
