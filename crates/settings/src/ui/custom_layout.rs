//! The editor of one custom layout (`[layouts.<name>]`): a choice of columns (left to right) or
//! rows (top to bottom), then the list of columns with their width or of rows with their height.

use eframe::egui::Ui;
use toml::{Table, Value};

use crate::keypath::KeyPath;

use super::generic;
use super::widgets::{self, Ctx};

/// Whether a custom layout is made of columns or of rows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Orientation {
    Columns,
    Rows,
}

impl Orientation {
    /// The key of the list in the layout table.
    pub(crate) const fn key(self) -> &'static str {
        match self {
            Self::Columns => "columns",
            Self::Rows => "rows",
        }
    }

    /// The key of the size of one column or row.
    const fn size_key(self) -> &'static str {
        match self {
            Self::Columns => "width",
            Self::Rows => "height",
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::Columns => "Columns",
            Self::Rows => "Rows",
        }
    }

    const fn hint(self) -> &'static str {
        match self {
            Self::Columns => "Columns from left to right, each with a width",
            Self::Rows => "Rows from top to bottom, each with a height (a monitor in portrait orientation)",
        }
    }

    const fn other(self) -> Self {
        match self {
            Self::Columns => Self::Rows,
            Self::Rows => Self::Columns,
        }
    }
}

/// Whether `path` is one custom layout (an entry of `[layouts]`).
pub(crate) fn is_layout(path: &KeyPath) -> bool {
    path.fits("layouts.*")
}

/// The orientation of the layout `entry`: rows if it has rows and no columns, else columns
/// (like Tessera reads it).
pub(crate) fn orientation_of(entry: Option<&Value>) -> Orientation {
    let table = entry.and_then(Value::as_table);
    let has = |key: &str| table.is_some_and(|t| t.contains_key(key));
    if has("rows") && !has("columns") { Orientation::Rows } else { Orientation::Columns }
}

/// The layout `entry` turned into `to`: its columns become rows (or the other way round), every
/// `width` a `height` (or the other way round), and an explicit `split` is mirrored, so that the
/// result is the same layout with the axes swapped. Other keys stay as they are. An entry that
/// already has a list of `to` is returned unchanged: existing columns or rows are never replaced.
pub(crate) fn converted(entry: &Value, to: Orientation) -> Value {
    let from = to.other();
    let mut table = entry.as_table().cloned().unwrap_or_default();
    if table.contains_key(to.key()) {
        return entry.clone();
    }
    let tracks = table.remove(from.key()).unwrap_or_else(|| Value::Array(Vec::new()));
    let tracks: Vec<Value> = tracks
        .as_array()
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    let Some(t) = item.as_table() else { return item.clone() };
                    let mut out = Table::new();
                    for (k, v) in t {
                        let key = if k == from.size_key() { to.size_key() } else { k.as_str() };
                        let value = match (k.as_str(), v.as_str()) {
                            ("split", Some("horizontal")) => Value::String("vertical".into()),
                            ("split", Some("vertical")) => Value::String("horizontal".into()),
                            _ => v.clone(),
                        };
                        out.insert(key.to_owned(), value);
                    }
                    Value::Table(out)
                })
                .collect()
        })
        .unwrap_or_default();
    table.insert(to.key().to_owned(), Value::Array(tracks));
    Value::Table(table)
}

/// The body of the layout at `path`: the choice of columns or rows, then the list.
pub(crate) fn body(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &KeyPath) {
    let current = ctx.value(path);
    let orientation = orientation_of(current.as_ref());
    // A (faulty) layout with both lists cannot be switched: that would replace one of them. Both
    // are shown below with the error, so that the user removes one.
    let both = has_both(current.as_ref());
    let mut chosen = None;
    widgets::grid(ui, (path, "orientation"), |ui| {
        let description = "Columns follow each other from left to right, rows from top to bottom. Switching \
                           turns the columns into rows (or the other way round): widths become heights and \
                           the arrangement inside each one is mirrored.";
        widgets::label(ui, ctx, path, "Arrangement", Some(description));
        ui.horizontal(|ui| {
            let resp = ui.add_enabled_ui(!ctx.locked(path) && !both, |ui| {
                widgets::combo((path, "orientation")).selected_text(orientation.label()).width(120.0).show_ui(
                    ui,
                    |ui| {
                        for o in [Orientation::Columns, Orientation::Rows] {
                            if ui.selectable_label(o == orientation, o.label()).on_hover_text(o.hint()).clicked()
                                && o != orientation
                            {
                                chosen = Some(o);
                            }
                        }
                    },
                );
            });
            if both {
                resp.response.on_disabled_hover_text(BOTH_HINT);
            }
            widgets::status_icons(ui, ctx, path);
        });
        ui.end_row();
    });
    if let Some(to) = chosen {
        switch(ctx, path, to);
    }
    // The list of the other orientation is not shown, unless the file has both (an error the
    // user can then fix by removing one of them).
    let current = ctx.value(path);
    let orientation = orientation_of(current.as_ref());
    let other = orientation.other().key();
    let skip = [other];
    generic::section(ui, ctx, path, if has_both(current.as_ref()) { &[] } else { &skip });
}

/// Why the choice is disabled for a layout with both lists.
const BOTH_HINT: &str = "The layout has both columns and rows. Remove one of the two lists below.";

/// Whether the layout `entry` has both columns and rows (an error).
fn has_both(entry: Option<&Value>) -> bool {
    entry.and_then(Value::as_table).is_some_and(|t| t.contains_key("columns") && t.contains_key("rows"))
}

/// Turns the layout at `path` into columns or rows ([`converted`]), as one undo step. A layout
/// with both lists stays as it is ([`converted`] never replaces existing data).
pub(crate) fn switch(ctx: &mut Ctx<'_>, path: &KeyPath, to: Orientation) {
    let current = ctx.value(path).unwrap_or_else(|| Value::Table(Table::new()));
    if orientation_of(Some(&current)) == to || has_both(Some(&current)) {
        return;
    }
    ctx.doc.end_edit();
    ctx.set(path, converted(&current, to));
    ctx.doc.end_edit();
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::ui::test_support::{doc, render, shows};
    use crate::ui::widgets::{Live, UiState};

    fn value(text: &str) -> Value {
        Value::Table(toml::from_str::<Table>(text).unwrap())
    }

    #[test]
    fn orientation_and_conversion() {
        assert_eq!(orientation_of(None), Orientation::Columns);
        assert_eq!(orientation_of(Some(&value(""))), Orientation::Columns);
        assert_eq!(orientation_of(Some(&value("rows = []"))), Orientation::Rows);
        assert_eq!(orientation_of(Some(&value("columns = []\nrows = []"))), Orientation::Columns);

        let wide = value(
            "columns = [{ kind = \"secondary\", width = 25, capacity = 2 }, { kind = \"primary\", width = 50 }, \
             { kind = \"tertiary\", split = \"horizontal\" }]",
        );
        let tall = converted(&wide, Orientation::Rows);
        let expected = value(
            "rows = [{ kind = \"secondary\", height = 25, capacity = 2 }, { kind = \"primary\", height = 50 }, \
             { kind = \"tertiary\", split = \"vertical\" }]",
        );
        assert_eq!(tall, expected);
        assert_eq!(converted(&tall, Orientation::Columns), wide, "back and forth gives the same layout");
        // Both read as the same layout with the axes swapped.
        let wide: tessera_core::layout::CustomLayout = wide.try_into().unwrap();
        let tall: tessera_core::layout::CustomLayout = tall.try_into().unwrap();
        assert!(tall.validate().is_ok());
        assert_eq!(tall.orientation(), tessera_core::layout::Orientation::Rows);
        let transpose = |r: tessera_core::Rect| tessera_core::Rect::new(r.y, r.x, r.height, r.width);
        let params = tessera_core::layout::CustomParams::default();
        let columns = wide.arrange(tessera_core::Rect::new(0, 0, 1600, 900), 5, &params);
        let rows = tall.arrange(tessera_core::Rect::new(0, 0, 900, 1600), 5, &params);
        assert_eq!(rows, columns.into_iter().map(transpose).collect::<Vec<_>>());
    }

    /// The page shows the choice and the fields of the chosen orientation (Width for columns,
    /// Height for rows); switching turns the columns into rows in the file, as one undo step.
    #[test]
    fn the_editor_shows_columns_or_rows() {
        let text = "[layouts.wide]\ncolumns = [{ kind = \"primary\", width = 60 }, { kind = \"tertiary\" }]\n";
        let mut d = doc(text);
        let path = KeyPath::parse("layouts.wide");
        let live = Live::default();
        let mut state =
            UiState { highlight: Some(KeyPath::parse("layouts.wide.columns[0].width")), ..UiState::default() };
        let texts = render(&mut d, &mut state, &live, |ui, ctx| body(ui, ctx, &path));
        assert!(shows(&texts, "Arrangement") && shows(&texts, "Columns"), "{texts:?}");
        assert!(shows(&texts, "Width") && !shows(&texts, "Height"), "{texts:?}");
        assert!(!shows(&texts, "Rows"), "the empty list of rows is not shown: {texts:?}");
        assert!(!d.is_dirty(), "rendering changes nothing");

        let mut state = UiState::default();
        let _ = render(&mut d, &mut state, &live, |_, ctx| switch(ctx, &path, Orientation::Rows));
        assert!(d.is_dirty());
        let saved = d.render().unwrap();
        assert!(saved.contains("rows = ["), "{saved}");
        assert!(saved.contains("height = 60"), "{saved}");
        assert!(!saved.contains("columns") && !saved.contains("width"), "{saved}");

        let mut state =
            UiState { highlight: Some(KeyPath::parse("layouts.wide.rows[0].height")), ..UiState::default() };
        let texts = render(&mut d, &mut state, &live, |ui, ctx| body(ui, ctx, &path));
        assert!(shows(&texts, "Rows") && shows(&texts, "Height") && !shows(&texts, "Width"), "{texts:?}");
        d.refresh();
        assert!(d.problems().at(&path).next().is_none(), "the rows are a valid layout");

        // A file with both shows both lists and the error at the choice.
        let mut d = doc("[layouts.wide]\ncolumns = [{ kind = \"primary\" }]\nrows = [{ kind = \"primary\" }]\n");
        let texts = render(&mut d, &mut UiState::default(), &live, |ui, ctx| body(ui, ctx, &path));
        assert!(shows(&texts, "Columns") && shows(&texts, "Rows"), "{texts:?}");
        d.refresh();
        assert!(d.problems().at(&path).any(|p| p.message.contains("either columns or rows")));
    }

    /// The Layout & gaps page uses this editor for every custom layout.
    #[test]
    fn the_layout_page_uses_the_editor() {
        let mut d = doc("[layouts.tall]
rows = [{ kind = \"primary\", height = 50 }, { kind = \"tertiary\" }]
");
        let live = Live::default();
        let mut state = UiState {
            highlight: Some(KeyPath::parse("layouts.tall.rows[0].height")),
            sub: Some(crate::ui::pages::Sub::of("custom")),
            ..UiState::default()
        };
        let texts = render(&mut d, &mut state, &live, crate::ui::pages::layout);
        assert!(shows(&texts, "Arrangement") && shows(&texts, "Rows") && shows(&texts, "Height"), "{texts:?}");
        assert!(!d.is_dirty());
    }

    // Adopted from the review of phase 1, attempt 12 (`review-tests/phase-1-attempt-12-settings.rs`).

    /// Switching is one undo step: undo brings back the columns (with the comment), redo the rows,
    /// and switching back and forth keeps capacity, split and unknown keys.
    #[test]
    fn p1v12_switch_is_one_undo_step_and_loses_nothing() {
        let text = "[layouts.wide]\n# my layout\ncolumns = [{ kind = \"secondary\", width = 25, capacity = 2, split = \"vertical\" }, { kind = \"primary\" }, { kind = \"tertiary\" }]\n";
        let mut d = doc(text);
        let path = KeyPath::parse("layouts.wide");
        let live = Live::default();
        let _ = render(&mut d, &mut UiState::default(), &live, |_, ctx| switch(ctx, &path, Orientation::Rows));
        let rows = d.render().unwrap();
        assert!(
            rows.contains("height = 25") && rows.contains("capacity = 2") && rows.contains("\"horizontal\""),
            "{rows}"
        );
        assert!(d.undo());
        assert_eq!(d.render().unwrap(), text, "undo restores the file exactly");
        assert!(!d.is_dirty());
        assert!(d.redo());
        assert_eq!(d.render().unwrap(), rows);
        let _ = render(&mut d, &mut UiState::default(), &live, |_, ctx| switch(ctx, &path, Orientation::Columns));
        let back = d.render().unwrap();
        assert!(
            back.contains("width = 25") && back.contains("capacity = 2") && back.contains("\"vertical\""),
            "{back}"
        );
    }

    /// P1v12-N3: in a (faulty) layout with both lists, choosing Rows keeps the existing rows (and
    /// the columns): nothing is overwritten, both lists stay visible with the error.
    #[test]
    fn p1v12_switch_with_both_lists_keeps_the_rows() {
        let text = "[layouts.wide]\ncolumns = [{ kind = \"primary\", width = 60 }]\nrows = [{ kind = \"primary\", height = 33 }, { kind = \"tertiary\" }]\n";
        let mut d = doc(text);
        let path = KeyPath::parse("layouts.wide");
        let live = Live::default();
        let _ = render(&mut d, &mut UiState::default(), &live, |_, ctx| switch(ctx, &path, Orientation::Rows));
        assert_eq!(d.render().unwrap(), text, "the file is unchanged");
        assert!(!d.is_dirty());
        let entry = d.effective_value(&path).cloned().unwrap();
        assert_eq!(converted(&entry, Orientation::Rows), entry, "existing rows are never replaced");
        assert_eq!(converted(&entry, Orientation::Columns), entry, "existing columns are never replaced");
        let texts = render(&mut d, &mut UiState::default(), &live, |ui, ctx| body(ui, ctx, &path));
        assert!(shows(&texts, "Columns") && shows(&texts, "Rows"), "{texts:?}");
        d.refresh();
        assert!(d.problems().at(&path).any(|p| p.message.contains("either columns or rows")));
    }
}
