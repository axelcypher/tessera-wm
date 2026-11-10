//! Format-preserving updates of `tessera.toml`.
//!
//! The editor works on plain value trees ([`toml::Table`]). When saving, the difference between
//! the values the file had when it was loaded and the edited values is applied to the original
//! [`toml_edit`] document, so everything that did not change keeps its exact text: comments,
//! blank lines, key order, quoting, number formats, inline tables and arrays.
//!
//! Rules of the patch:
//!
//! * A changed scalar keeps the decoration around it (e.g. the trailing `# comment`).
//! * Tables (standard or inline) are patched key by key. A removed key disappears together with
//!   the comment lines directly above it; a key that was renamed without changing its value
//!   (a hotkey binding that got a new key combination) is renamed in place.
//! * Arrays are aligned element by element: unchanged elements are kept verbatim (also when they
//!   were moved), modified elements are patched in place (keeping their comments), new elements
//!   are formatted like their neighbours. Reordering `[[rules]]` moves each rule together with
//!   the comments above it.
//! * New values are appended to their table. New sections become `[section]` tables, large or
//!   map-like tables become standard tables, small ones inline tables; inside `[[array]]`
//!   elements new tables are always inline (so they cannot end up under the wrong element).
//! * Comments after an element of a multi-line array (`"memory", # RAM usage`) stay with that
//!   element when elements are added, removed or moved.
//! * New strings with line breaks are written as one-line strings with escapes (`"a\nb"`).
//! * The line endings of the original text are restored ([`crate::line_endings`]).
//! * After patching and restoring the line endings, the result is parsed again and compared
//!   with the intended values; any difference is reported as [`PatchError::Mismatch`] instead of
//!   writing a wrong file.

use std::collections::HashSet;

use toml::{Table, Value};
use toml_edit::{Array, ArrayOfTables, DocumentMut, InlineTable, Item, Key, Table as ETable, Value as EValue};

use crate::keypath::KeyPath;
use crate::value::{diff, normalized, same, same_table};

/// Distance between the positions of existing tables after spreading (room for insertions).
const GAP: isize = 1024;

/// How a new table should be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    /// A `[header]` section (or `[[header]]` for arrays of tables).
    Standard,
    /// An inline table `{ a = 1 }` (or an inline array of inline tables).
    Inline,
}

/// Errors of [`render`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PatchError {
    /// The original text is not valid TOML.
    #[error("the file is not valid TOML: {0}")]
    Parse(String),
    /// The document structure does not match its values (internal error).
    #[error("internal error while updating the file: {0}")]
    Internal(String),
    /// The patched document does not contain the intended values (internal error).
    #[error("internal error: the updated file would not contain the intended values at {}", .0.join(", "))]
    Mismatch(Vec<String>),
}

/// Optional style preference for new tables at a path (e.g. from the schema).
pub type StyleHint<'a> = &'a dyn Fn(&KeyPath) -> Option<Style>;

/// Where a table lives; decides how new sub-tables are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Where {
    Root,
    /// A standard table outside arrays of tables.
    Standard,
    /// Inside an element of an array of tables, or a dotted table: new tables are inline.
    Nested,
}

struct Ctx<'a> {
    hint: StyleHint<'a>,
    /// Position for the next new top level table.
    next_root: isize,
}

/// Applies the changes from `from` to `to` to `text` (whose values are `from`) and returns the
/// new text with the line endings of `text`. The final text is verified to contain exactly the
/// values `to` (modulo empty tables). Without changes, `text` is returned unchanged.
pub fn render(text: &str, to: &Table, hint: StyleHint<'_>) -> Result<String, PatchError> {
    let mut doc: DocumentMut = text.parse().map_err(|e: toml_edit::TomlError| PatchError::Parse(e.to_string()))?;
    let from: Table = toml::from_str(text).map_err(|e| PatchError::Parse(e.to_string()))?;
    if same_table(&from, to) {
        return Ok(text.to_owned());
    }
    patch_document(&mut doc, &from, to, hint)?;
    let out = crate::line_endings::restore(text, &doc.to_string());
    verify(&out, to)?;
    Ok(out)
}

/// Checks that `text` parses to `expected` (modulo empty tables; compared with
/// [`same_table`], so `nan` matches itself).
pub fn verify(text: &str, expected: &Table) -> Result<(), PatchError> {
    let back: Table = toml::from_str(text).map_err(|e| PatchError::Internal(format!("result does not parse: {e}")))?;
    let (a, b) = (normalized(&back), normalized(expected));
    if !same_table(&a, &b) {
        let paths = diff(&a, &b).into_iter().map(|c| c.path.to_string()).collect();
        return Err(PatchError::Mismatch(paths));
    }
    Ok(())
}

/// Updates `doc`, whose values are `from`, so that its values become `to`.
pub fn patch_document(doc: &mut DocumentMut, from: &Table, to: &Table, hint: StyleHint<'_>) -> Result<(), PatchError> {
    let root = doc.as_table_mut();
    for_each_table(root, &mut |t| {
        if let Some(p) = t.position() {
            t.set_position(Some(p.saturating_mul(GAP)));
        }
    });
    let next_root = max_position(root).unwrap_or(0).saturating_add(GAP);
    let mut ctx = Ctx { hint, next_root };
    patch_table(root, from, to, Where::Root, &KeyPath::root(), &mut ctx)
}

fn for_each_table(t: &mut ETable, f: &mut dyn FnMut(&mut ETable)) {
    f(t);
    for (_, item) in t.iter_mut() {
        match item {
            Item::Table(c) => for_each_table(c, f),
            Item::ArrayOfTables(a) => {
                for c in a.iter_mut() {
                    for_each_table(c, f);
                }
            }
            _ => {}
        }
    }
}

fn max_position(t: &ETable) -> Option<isize> {
    let mut max = t.position();
    for (_, item) in t.iter() {
        let child = match item {
            Item::Table(c) => max_position(c),
            Item::ArrayOfTables(a) => a.iter().filter_map(max_position).max(),
            _ => None,
        };
        max = max.max(child);
    }
    max
}

fn min_position(t: &ETable) -> Option<isize> {
    let mut min = t.position();
    for (_, item) in t.iter() {
        let child = match item {
            Item::Table(c) => min_position(c),
            Item::ArrayOfTables(a) => a.iter().filter_map(min_position).min(),
            _ => None,
        };
        min = match (min, child) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
    }
    min
}

fn shift_positions(t: &mut ETable, delta: isize) {
    if delta != 0 {
        for_each_table(t, &mut |x| {
            if let Some(p) = x.position() {
                x.set_position(Some(p.saturating_add(delta)));
            }
        });
    }
}

/// Converts a value to a freshly formatted `toml_edit` value (inline syntax).
#[must_use]
pub fn to_edit_value(v: &Value) -> EValue {
    match v {
        Value::String(s) => string_value(s),
        Value::Integer(i) => EValue::from(*i),
        Value::Float(f) => EValue::from(*f),
        Value::Boolean(b) => EValue::from(*b),
        Value::Datetime(d) => {
            d.to_string().parse::<toml_edit::Datetime>().map_or_else(|_| EValue::from(d.to_string()), EValue::from)
        }
        Value::Array(a) => {
            let mut arr = Array::new();
            for x in a {
                arr.push(to_edit_value(x));
            }
            EValue::Array(arr)
        }
        Value::Table(t) => {
            let mut it = InlineTable::new();
            for (k, x) in t {
                it.insert(k, to_edit_value(x));
            }
            EValue::InlineTable(it)
        }
    }
}

/// A string value. A string with line breaks is written as a one-line basic string with escape
/// sequences (`"two\nlines"`): a multi-line string would contain raw line breaks, which belong to
/// the value and therefore could not follow the line endings of the file.
fn string_value(s: &str) -> EValue {
    if !s.contains(['\n', '\r']) {
        return EValue::from(s);
    }
    let mut quoted = String::with_capacity(s.len() + 8);
    quoted.push('"');
    for c in s.chars() {
        match c {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            '\t' => quoted.push_str("\\t"),
            '\u{8}' => quoted.push_str("\\b"),
            '\u{c}' => quoted.push_str("\\f"),
            c if c.is_control() => quoted.push_str(&format!("\\u{:04X}", u32::from(c))),
            c => quoted.push(c),
        }
    }
    quoted.push('"');
    quoted.parse::<EValue>().unwrap_or_else(|_| EValue::from(s))
}

/// Renames and removals that turn the keys of `from` into the keys of `to`. A removed and an
/// added key with identical values form a rename.
fn key_moves<'a>(from: &'a Table, to: &'a Table) -> (Vec<(&'a str, &'a str)>, Vec<&'a str>) {
    let removed: Vec<&str> = from.keys().filter(|k| !to.contains_key(*k)).map(String::as_str).collect();
    let added: Vec<&str> = to.keys().filter(|k| !from.contains_key(*k)).map(String::as_str).collect();
    let mut used: HashSet<&str> = HashSet::new();
    let mut renames = Vec::new();
    for a in added {
        if let Some(r) = removed
            .iter()
            .find(|r| !used.contains(**r) && from.get(**r).zip(to.get(a)).is_some_and(|(x, y)| same(x, y)))
        {
            used.insert(r);
            renames.push((*r, a));
        }
    }
    let removals = removed.into_iter().filter(|r| !used.contains(r)).collect();
    (renames, removals)
}

fn rename_in_table(t: &mut ETable, old: &str, new: &str) {
    let keys: Vec<String> = t.iter().map(|(k, _)| k.to_owned()).collect();
    let mut entries: Vec<(Key, Item)> = Vec::with_capacity(keys.len());
    for k in keys {
        if let Some(e) = t.remove_entry(&k) {
            entries.push(e);
        }
    }
    for (key, item) in entries {
        if key.get() == old {
            let renamed =
                Key::new(new).with_leaf_decor(key.leaf_decor().clone()).with_dotted_decor(key.dotted_decor().clone());
            t.insert_formatted(&renamed, item);
        } else {
            t.insert_formatted(&key, item);
        }
    }
}

fn rename_in_inline(t: &mut InlineTable, old: &str, new: &str) {
    let keys: Vec<String> = t.iter().map(|(k, _)| k.to_owned()).collect();
    let mut entries: Vec<(Key, EValue)> = Vec::with_capacity(keys.len());
    for k in keys {
        if let Some(e) = t.remove_entry(&k) {
            entries.push(e);
        }
    }
    for (key, value) in entries {
        if key.get() == old {
            let renamed =
                Key::new(new).with_leaf_decor(key.leaf_decor().clone()).with_dotted_decor(key.dotted_decor().clone());
            t.insert_formatted(&renamed, value);
        } else {
            t.insert_formatted(&key, value);
        }
    }
}

fn patch_table(
    t: &mut ETable,
    from: &Table,
    to: &Table,
    place: Where,
    path: &KeyPath,
    ctx: &mut Ctx<'_>,
) -> Result<(), PatchError> {
    let (renames, removals) = key_moves(from, to);
    for (old, new) in &renames {
        rename_in_table(t, old, new);
    }
    for r in removals {
        t.remove(r);
    }
    let renamed: HashSet<&str> = renames.iter().map(|(_, n)| *n).collect();
    // Children of dotted tables must stay inline: a `[header]` would be a different syntax.
    let child_place = match place {
        Where::Root | Where::Standard if !t.is_dotted() => Where::Standard,
        _ => Where::Nested,
    };
    for (k, tv) in to {
        if renamed.contains(k.as_str()) {
            continue;
        }
        let child_path = path.key(k.clone());
        match from.get(k) {
            Some(fv) if same(fv, tv) => {}
            Some(fv) => {
                let item = t.get_mut(k).ok_or_else(|| PatchError::Internal(format!("'{child_path}' is missing")))?;
                patch_item(item, fv, tv, child_place, &child_path, ctx)?;
            }
            None => {
                if matches!(tv, Value::Table(x) if x.is_empty()) {
                    continue;
                }
                let mut next = match place {
                    Where::Root => ctx.next_root,
                    _ => max_position(t).unwrap_or(0).saturating_add(1),
                };
                let item = new_item(tv, place == Where::Root, child_place, &child_path, ctx, &mut next);
                if place == Where::Root {
                    ctx.next_root = next.saturating_add(GAP);
                }
                if item.is_value() && t.is_implicit() {
                    t.set_implicit(false);
                }
                t.insert(k, item);
            }
        }
    }
    Ok(())
}

fn patch_inline(t: &mut InlineTable, from: &Table, to: &Table, path: &KeyPath) -> Result<(), PatchError> {
    let (renames, removals) = key_moves(from, to);
    for (old, new) in &renames {
        rename_in_inline(t, old, new);
    }
    for r in removals {
        t.remove(r);
    }
    let renamed: HashSet<&str> = renames.iter().map(|(_, n)| *n).collect();
    for (k, tv) in to {
        if renamed.contains(k.as_str()) {
            continue;
        }
        let child_path = path.key(k.clone());
        match from.get(k) {
            Some(fv) if same(fv, tv) => {}
            Some(fv) => {
                let v = t.get_mut(k).ok_or_else(|| PatchError::Internal(format!("'{child_path}' is missing")))?;
                patch_value(v, fv, tv, &child_path)?;
            }
            None => {
                t.insert(k, to_edit_value(tv));
            }
        }
    }
    Ok(())
}

fn patch_item(
    item: &mut Item,
    from: &Value,
    to: &Value,
    place: Where,
    path: &KeyPath,
    ctx: &mut Ctx<'_>,
) -> Result<(), PatchError> {
    match (item, from, to) {
        (Item::Table(t), Value::Table(f), Value::Table(n)) => patch_table(t, f, n, place, path, ctx),
        (Item::Value(v), _, _) => patch_value(v, from, to, path),
        (Item::ArrayOfTables(a), Value::Array(f), Value::Array(n))
            if !n.is_empty() && n.iter().all(Value::is_table) =>
        {
            patch_aot(a, f, n, path, ctx)
        }
        (item, _, _) => {
            // The kind changed (e.g. a section became a plain value): rewrite this item.
            *item = Item::Value(to_edit_value(to));
            Ok(())
        }
    }
}

fn patch_value(v: &mut EValue, from: &Value, to: &Value, path: &KeyPath) -> Result<(), PatchError> {
    match (&mut *v, from, to) {
        (EValue::InlineTable(t), Value::Table(f), Value::Table(n)) => patch_inline(t, f, n, path),
        (EValue::Array(a), Value::Array(f), Value::Array(n)) => patch_array(a, f, n, path),
        _ => {
            let decor = v.decor().clone();
            *v = to_edit_value(to);
            *v.decor_mut() = decor;
            Ok(())
        }
    }
}

/// How an element of the new array is obtained.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    /// The unchanged element at this index of the old array.
    Keep(usize),
    /// The old element at the first index, updated to the new element at the second index.
    Patch(usize, usize),
    /// A new element (index into the new array).
    New(usize),
}

/// Similarity of two table elements: (identical key/value pairs, keys present in both).
fn similarity(a: &Value, b: &Value) -> (usize, usize) {
    match (a, b) {
        (Value::Table(x), Value::Table(y)) => {
            let shared: Vec<(&Value, &Value)> = x.iter().filter_map(|(k, v)| Some((v, y.get(k)?))).collect();
            (shared.iter().filter(|(v, w)| same(v, w)).count(), shared.len())
        }
        _ => (0, 0),
    }
}

/// Aligns the elements of two arrays: identical elements are matched first (wherever they
/// moved), the remaining new elements are paired with the most similar remaining old element.
fn align(from: &[Value], to: &[Value]) -> Vec<Op> {
    let mut used = vec![false; from.len()];
    let mut matched: Vec<Option<usize>> = vec![None; to.len()];
    for (ei, e) in to.iter().enumerate() {
        // Prefer the same index, then the first unused equal element.
        let here = from.get(ei).filter(|b| !used[ei] && same(b, e)).map(|_| ei);
        if let Some(bi) = here.or_else(|| (0..from.len()).find(|&bi| !used[bi] && same(&from[bi], e))) {
            used[bi] = true;
            matched[ei] = Some(bi);
        }
    }
    let mut ops = Vec::with_capacity(to.len());
    for (ei, m) in matched.iter().enumerate() {
        if let Some(bi) = m {
            ops.push(Op::Keep(*bi));
            continue;
        }
        let tables = to[ei].is_table();
        let candidate = if tables {
            // A modified element shares at least one identical value with its old version, or
            // it stayed at its index of an array whose length did not change. Anything else is
            // a new element (so comments of a deleted element never move to a new one).
            let same_len = from.len() == to.len();
            (0..from.len())
                .filter(|&bi| !used[bi])
                .map(|bi| (similarity(&from[bi], &to[ei]), bi))
                .filter(|((equal, shared), bi)| *equal > 0 || (same_len && *bi == ei && *shared > 0))
                // Most identical values; on ties the element closest to the new position.
                .max_by(|a, b| a.0.cmp(&b.0).then(b.1.abs_diff(ei).cmp(&a.1.abs_diff(ei))))
                .map(|(_, bi)| bi)
        } else {
            (0..from.len()).find(|&bi| !used[bi])
        };
        match candidate {
            Some(bi) => {
                used[bi] = true;
                ops.push(Op::Patch(bi, ei));
            }
            None => ops.push(Op::New(ei)),
        }
    }
    ops
}

fn first_line_prefix(v: &EValue) -> Option<String> {
    let prefix = v.decor().prefix()?.as_str()?;
    let idx = prefix.rfind('\n')?;
    Some(format!("\n{}", &prefix[idx + 1..]))
}

/// Splits decoration text at its first line break: the rest of the current line (e.g. the
/// comment after an element's comma) and everything from the line break on.
fn split_first_line(text: &str) -> (&str, &str) {
    match text.find('\n') {
        Some(i) if i > 0 && text.as_bytes()[i - 1] == b'\r' => text.split_at(i - 1),
        Some(i) => text.split_at(i),
        None => (text, ""),
    }
}

/// `tail` (the rest of a line, possibly a comment) followed by `rest`; a comment always ends
/// with a line break so that it cannot swallow what follows.
fn join_decor(tail: &str, rest: &str, newline: &str) -> String {
    if tail.contains('#') && !rest.starts_with(['\n', '\r']) {
        format!("{tail}{newline}{rest}")
    } else {
        format!("{tail}{rest}")
    }
}

fn raw_prefix(v: &EValue) -> &str {
    v.decor().prefix().and_then(|p| p.as_str()).unwrap_or("")
}

fn patch_array(arr: &mut Array, from: &[Value], to: &[Value], path: &KeyPath) -> Result<(), PatchError> {
    let old: Vec<EValue> = arr.iter().cloned().collect();
    if old.len() != from.len() {
        return Err(PatchError::Internal(format!("array '{path}' does not match its values")));
    }
    let multiline_prefix = old.iter().find_map(first_line_prefix);
    let ops = align(from, to);
    let mut values = Vec::with_capacity(ops.len());
    for op in &ops {
        let v = match *op {
            Op::Keep(b) => old[b].clone(),
            Op::Patch(b, e) => {
                let mut v = old[b].clone();
                patch_value(&mut v, &from[b], &to[e], &path.index(e))?;
                v
            }
            Op::New(e) => {
                let mut v = to_edit_value(&to[e]);
                v.decor_mut().set_suffix("");
                v
            }
        };
        values.push(v);
    }
    let Some(new_prefix) = multiline_prefix else {
        // Single line arrays get canonical spacing (they cannot contain comments): `[a, b]`.
        arr.clear();
        for (i, mut v) in values.into_iter().enumerate() {
            v.decor_mut().clear();
            v.decor_mut().set_prefix(if i == 0 { "" } else { " " });
            arr.push_formatted(v);
        }
        return Ok(());
    };
    // Multi-line arrays: the text after an element's comma up to the end of its line (its
    // comment) is stored before the next element (or in the array's trailing text after the
    // last one). Every element takes that comment along, wherever it ends up.
    let trailing = arr.trailing().as_str().unwrap_or("").to_owned();
    let (open_tail, first_rest) = split_first_line(raw_prefix(&old[0]));
    let mut tails: Vec<&str> = Vec::with_capacity(old.len());
    let mut rests: Vec<&str> = vec![first_rest];
    for v in &old[1..] {
        let (tail, rest) = split_first_line(raw_prefix(v));
        tails.push(tail);
        rests.push(rest);
    }
    let (last_tail, trailing_rest) = split_first_line(&trailing);
    tails.push(last_tail);
    let newline = if new_prefix.contains('\r') || trailing.contains('\r') { "\r\n" } else { "\n" };
    let mut previous_tail = open_tail.to_owned();
    arr.clear();
    for (op, mut v) in ops.iter().zip(values) {
        let (tail, rest) = match *op {
            Op::Keep(b) | Op::Patch(b, _) => (tails[b], rests[b]),
            Op::New(_) => ("", new_prefix.as_str()),
        };
        v.decor_mut().set_prefix(join_decor(&previous_tail, rest, newline));
        previous_tail = tail.to_owned();
        arr.push_formatted(v);
    }
    arr.set_trailing(join_decor(&previous_tail, trailing_rest, newline));
    Ok(())
}

fn patch_aot(
    aot: &mut ArrayOfTables,
    from: &[Value],
    to: &[Value],
    path: &KeyPath,
    ctx: &mut Ctx<'_>,
) -> Result<(), PatchError> {
    let old: Vec<ETable> = aot.iter().cloned().collect();
    if old.len() != from.len() {
        return Err(PatchError::Internal(format!("array of tables '{path}' does not match its values")));
    }
    let spans: Vec<(isize, isize)> =
        old.iter().map(|t| (min_position(t).unwrap_or(0), max_position(t).unwrap_or(0))).collect();
    let start = spans.iter().map(|s| s.0).min().unwrap_or(0);
    let end = spans.iter().map(|s| s.1).max().unwrap_or(0);
    let mut cursor = start;
    let mut tables = Vec::with_capacity(to.len());
    for op in align(from, to) {
        let mut t = match op {
            Op::Keep(b) => old[b].clone(),
            Op::Patch(b, e) => {
                let mut t = old[b].clone();
                let (Value::Table(f), Value::Table(n)) = (&from[b], &to[e]) else {
                    return Err(PatchError::Internal(format!("element of '{path}' is not a table")));
                };
                patch_table(&mut t, f, n, Where::Nested, &path.index(e), ctx)?;
                t
            }
            Op::New(e) => {
                let Value::Table(n) = &to[e] else {
                    return Err(PatchError::Internal(format!("element of '{path}' is not a table")));
                };
                let mut next = 0;
                new_table(n, Where::Nested, &path.index(e), ctx, &mut next)
            }
        };
        // Lay the elements out one after another, keeping each element's sub-tables with it.
        let (lo, hi) = (min_position(&t).unwrap_or(cursor), max_position(&t).unwrap_or(cursor));
        shift_positions(&mut t, cursor - lo);
        if t.position().is_none() {
            t.set_position(Some(cursor));
        }
        cursor = cursor.saturating_add(hi - lo + 1);
        tables.push(t);
    }
    if cursor > end.saturating_add(GAP) {
        return Err(PatchError::Internal(format!("too many new elements in '{path}'")));
    }
    aot.clear();
    for t in tables {
        aot.push(t);
    }
    Ok(())
}

/// Whether a new table at `path` should be written as a standard table.
fn standard_table(t: &Table, path: &KeyPath, at_root: bool, ctx: &Ctx<'_>) -> bool {
    if at_root {
        return true;
    }
    if let Some(style) = (ctx.hint)(path) {
        return style == Style::Standard;
    }
    t.values().any(|v| v.is_table() || is_table_array(v))
        || t.len() > 4
        || to_edit_value(&Value::Table(t.clone())).to_string().len() > 60
}

fn is_table_array(v: &Value) -> bool {
    matches!(v, Value::Array(a) if !a.is_empty() && a.iter().all(Value::is_table))
}

/// A new item for a value that did not exist before.
fn new_item(v: &Value, at_root: bool, place: Where, path: &KeyPath, ctx: &mut Ctx<'_>, next: &mut isize) -> Item {
    if place == Where::Nested {
        // A list of tables (the window variants of a rule) one table per line, so that it stays
        // readable; still inline, so it cannot end up under the wrong element.
        if let Value::Array(a) = v
            && is_table_array(v)
        {
            return Item::Value(new_inline_array(a));
        }
        return Item::Value(to_edit_value(v));
    }
    match v {
        Value::Table(t) if standard_table(t, path, at_root, ctx) => Item::Table(new_table(t, place, path, ctx, next)),
        Value::Array(a) if is_table_array(v) => {
            let big = a.iter().any(|e| e.as_table().is_some_and(|t| standard_table(t, &path.index(0), false, ctx)));
            let style = (ctx.hint)(path);
            if style == Some(Style::Standard) || (style.is_none() && (at_root || big)) {
                let mut aot = ArrayOfTables::new();
                for (i, e) in a.iter().enumerate() {
                    if let Value::Table(t) = e {
                        aot.push(new_table(t, Where::Nested, &path.index(i), ctx, next));
                    }
                }
                Item::ArrayOfTables(aot)
            } else {
                Item::Value(new_inline_array(a))
            }
        }
        other => Item::Value(to_edit_value(other)),
    }
}

/// Arrays of inline tables are written one element per line.
fn new_inline_array(a: &[Value]) -> EValue {
    let mut arr = Array::new();
    for e in a {
        let mut v = to_edit_value(e);
        v.decor_mut().set_prefix("\n    ");
        v.decor_mut().set_suffix("");
        arr.push_formatted(v);
    }
    arr.set_trailing_comma(true);
    arr.set_trailing("\n");
    EValue::Array(arr)
}

fn new_table(t: &Table, place: Where, path: &KeyPath, ctx: &mut Ctx<'_>, next: &mut isize) -> ETable {
    let mut et = ETable::new();
    et.set_position(Some(*next));
    *next = next.saturating_add(1);
    let mut has_values = false;
    for (k, v) in t {
        if matches!(v, Value::Table(x) if x.is_empty()) {
            continue;
        }
        let item = new_item(v, false, place, &path.key(k.clone()), ctx, next);
        has_values |= item.is_value();
        et.insert(k, item);
    }
    if !has_values && !t.is_empty() && place != Where::Nested {
        et.set_implicit(true);
    }
    et
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::{get, remove, rename_key, set};

    fn no_hint(_: &KeyPath) -> Option<Style> {
        None
    }

    fn edit(text: &str, f: impl FnOnce(&mut Table)) -> String {
        let mut to: Table = toml::from_str(text).unwrap();
        f(&mut to);
        render(text, &to, &no_hint).unwrap()
    }

    fn p(s: &str) -> KeyPath {
        KeyPath::parse(s)
    }

    /// Window variants of an app (`[[rules.windows]]` blocks): a changed, an added and a removed
    /// variant keep the other blocks and their comments; a new variant is written inline.
    #[test]
    fn window_variant_blocks_are_patched_in_place() {
        let text = concat!(
            "[[rules]]\nname = \"Obsidian\"\nexe = \"Obsidian.exe\"\n\n",
            "# settings window\n[[rules.windows]]\ntitle = { starts_with = \"Einstellungen - \" }\naction = \"float\"\n\n",
            "[[rules.windows]]\nclass = \"Popup\"\naction = \"ignore\"\n\n",
            "[[rules]]\nexe = \"chrome.exe\"\n",
        );
        let out = edit(text, |t| {
            set(t, &p("rules[0].windows[0].action"), Value::String("tile".into())).unwrap();
            remove(t, &p("rules[0].windows[1]")).unwrap();
            let variant: Table = toml::from_str("title = \"Find\"\nborder = false").unwrap();
            let mut chrome = get(t, &p("rules[1]")).and_then(Value::as_table).cloned().unwrap();
            chrome.insert("windows".into(), Value::Array(vec![Value::Table(variant)]));
            set(t, &p("rules[1]"), Value::Table(chrome)).unwrap();
        });
        let kept =
            "# settings window\n[[rules.windows]]\ntitle = { starts_with = \"Einstellungen - \" }\naction = \"tile\"";
        assert!(out.contains(kept), "{out}");
        assert!(!out.contains("Popup"), "{out}");
        assert!(out.contains("windows = [\n    { title = \"Find\", border = false },\n]"), "{out}");
        let back: Table = toml::from_str(&out).unwrap();
        assert_eq!(back["rules"][1]["windows"][0]["title"].as_str(), Some("Find"));
    }

    const COMMENTED: &str = r#"# Tessera configuration
# (my personal notes)

[daemon]
log_level = "info"            # error | warn | info | debug | trace
watch_config = true

[general]
# I like big steps
resize_delta = 50             # pixels
focus_follows_mouse = false
default_workspaces = ["1", "2", "3"]

[hotkeys.bindings]
"alt+q" = "close"   # close it
"alt+m" = "minimize"
"alt+h" = "focus left"

# My rules
[[rules]]
# Spotify on the side
exe = "Spotify.exe"
workspace = "music"

[[rules]]
# Firefox
exe = "firefox.exe"
workspace = "web"

[[rules]]
class = "TaskManagerWindow"
action = "float"

[bar]
enabled = true
right = [
    "cpu",    # load
    "memory",
]
"#;

    #[test]
    fn unchanged_document_is_identical() {
        assert_eq!(edit(COMMENTED, |_| {}), COMMENTED);
    }

    #[test]
    fn scalar_change_keeps_comments() {
        let out = edit(COMMENTED, |t| set(t, &p("general.resize_delta"), Value::Integer(75)).unwrap());
        assert_eq!(out, COMMENTED.replace("resize_delta = 50 ", "resize_delta = 75 "));
        assert!(out.contains("resize_delta = 75             # pixels"));
        assert!(out.contains("# I like big steps\nresize_delta"));
    }

    #[test]
    fn string_change_keeps_trailing_comment() {
        let out = edit(COMMENTED, |t| set(t, &p("daemon.log_level"), Value::String("debug".into())).unwrap());
        assert!(out.contains("log_level = \"debug\"            # error | warn"), "{out}");
        assert_eq!(out.lines().count(), COMMENTED.lines().count());
    }

    #[test]
    fn new_key_is_appended_to_its_section() {
        let out = edit(COMMENTED, |t| set(t, &p("daemon.tray_icon"), Value::Boolean(false)).unwrap());
        assert!(out.contains("watch_config = true\ntray_icon = false\n"), "{out}");
        assert_eq!(out.replace("tray_icon = false\n", ""), COMMENTED);
    }

    #[test]
    fn new_section_is_appended() {
        let out = edit(COMMENTED, |t| set(t, &p("wallpaper.enabled"), Value::Boolean(true)).unwrap());
        assert!(out.ends_with("[wallpaper]\nenabled = true\n"), "{out}");
        assert!(out.starts_with(COMMENTED.trim_end()));
    }

    #[test]
    fn removed_key_disappears_alone() {
        let out = edit(COMMENTED, |t| {
            remove(t, &p("general.focus_follows_mouse"));
        });
        assert!(!out.contains("focus_follows_mouse"));
        assert_eq!(out.lines().count(), COMMENTED.lines().count() - 1);
        assert!(out.contains("# I like big steps"));
    }

    #[test]
    fn renamed_binding_stays_in_place() {
        let out = edit(COMMENTED, |t| {
            assert!(rename_key(t, &p("hotkeys.bindings"), "alt+q", "alt+shift+q"));
        });
        assert!(out.contains("\"alt+shift+q\" = \"close\"   # close it\n\"alt+m\""), "{out}");
    }

    #[test]
    fn reordered_rules_move_with_their_comments() {
        let out = edit(COMMENTED, |t| {
            let rules = t.get_mut("rules").unwrap().as_array_mut().unwrap();
            rules.swap(0, 1);
        });
        let firefox = out.find("# Firefox\nexe = \"firefox.exe\"").unwrap();
        let spotify = out.find("# Spotify on the side\nexe = \"Spotify.exe\"").unwrap();
        assert!(firefox < spotify, "{out}");
        assert!(out.find("[bar]").unwrap() > spotify);
        let back: Table = toml::from_str(&out).unwrap();
        assert_eq!(back["rules"][0]["exe"].as_str(), Some("firefox.exe"));
    }

    #[test]
    fn modified_rule_keeps_comment_and_others_untouched() {
        let out = edit(COMMENTED, |t| {
            set(t, &p("rules[1].workspace"), Value::String("browser".into())).unwrap();
            set(t, &p("rules[1].follow"), Value::Boolean(true)).unwrap();
        });
        assert!(out.contains("# Firefox\nexe = \"firefox.exe\"\nworkspace = \"browser\"\nfollow = true\n"), "{out}");
        assert!(out.contains("# Spotify on the side\nexe = \"Spotify.exe\"\nworkspace = \"music\"\n"));
    }

    #[test]
    fn removed_and_added_rules() {
        let out = edit(COMMENTED, |t| {
            let rules = t.get_mut("rules").unwrap().as_array_mut().unwrap();
            rules.remove(0);
            let mut r = Table::new();
            r.insert("exe".into(), Value::String("Teams.exe".into()));
            r.insert("title".into(), toml::from_str::<Table>("x = { regex = \"(?i)meeting\" }").unwrap()["x"].clone());
            rules.push(Value::Table(r));
        });
        assert!(!out.contains("Spotify"));
        assert!(out.contains("# Firefox"));
        assert!(out.contains("[[rules]]\nexe = \"Teams.exe\"\ntitle = { regex = \"(?i)meeting\" }\n"), "{out}");
        // The new rule is placed after the existing ones and before [bar].
        assert!(out.find("Teams.exe").unwrap() > out.find("TaskManagerWindow").unwrap());
        assert!(out.find("Teams.exe").unwrap() < out.find("[bar]").unwrap());
    }

    #[test]
    fn rule_inserted_at_the_top() {
        let out = edit(COMMENTED, |t| {
            let rules = t.get_mut("rules").unwrap().as_array_mut().unwrap();
            let mut r = Table::new();
            r.insert("exe".into(), Value::String("first.exe".into()));
            rules.insert(0, Value::Table(r));
        });
        let back: Table = toml::from_str(&out).unwrap();
        assert_eq!(back["rules"][0]["exe"].as_str(), Some("first.exe"));
        assert_eq!(back["rules"].as_array().unwrap().len(), 4);
        assert!(out.contains("# My rules\n[[rules]]\n# Spotify"), "{out}");
    }

    #[test]
    fn all_rules_removed() {
        let out = edit(COMMENTED, |t| {
            t.insert("rules".into(), Value::Array(Vec::new()));
        });
        let back: Table = toml::from_str(&out).unwrap();
        assert_eq!(back["rules"].as_array().unwrap().len(), 0);
        assert!(out.contains("[bar]"));
    }

    #[test]
    fn multiline_array_keeps_comments() {
        let out = edit(COMMENTED, |t| {
            let right = get(t, &p("bar.right")).unwrap().as_array().unwrap().clone();
            let mut new = right.clone();
            new.push(Value::String("clock".into()));
            set(t, &p("bar.right"), Value::Array(new)).unwrap();
        });
        assert!(out.contains("right = [\n    \"cpu\",    # load\n    \"memory\",\n    \"clock\",\n]"), "{out}");
    }

    #[test]
    fn single_line_array_change() {
        let out = edit(COMMENTED, |t| {
            let v: Vec<Value> = ["3", "1", "x"].iter().map(|s| Value::String((*s).into())).collect();
            set(t, &p("general.default_workspaces"), Value::Array(v)).unwrap();
        });
        assert!(out.contains("default_workspaces = [\"3\", \"1\", \"x\"]\n"), "{out}");
    }

    #[test]
    fn nested_new_tables() {
        let out = edit(COMMENTED, |t| {
            set(t, &p("hotkeys.modes.resize.enter"), Value::String("alt+r".into())).unwrap();
            set(t, &p("hotkeys.modes.resize.bindings.h"), Value::String("resize-edge left increase".into())).unwrap();
            set(t, &p("border.colors.single"), Value::String("#ff0000".into())).unwrap();
        });
        let back: Table = toml::from_str(&out).unwrap();
        assert_eq!(back["hotkeys"]["modes"]["resize"]["enter"].as_str(), Some("alt+r"));
        assert!(out.contains("[border]\ncolors = { single = \"#ff0000\" }\n"), "{out}");
        assert!(!out.contains("[hotkeys.modes]\n"), "intermediate tables are implicit: {out}");
    }

    #[test]
    fn new_monitors_use_inline_workspaces() {
        let out = edit("", |t| {
            let m: Table = toml::from_str(
                "name = \"main\"\nmatch = { name = \"DELL\" }\nworkspaces = [{ name = \"code\" }, { name = \"web\" }]\n",
            )
            .unwrap();
            t.insert("monitors".into(), Value::Array(vec![Value::Table(m)]));
        });
        assert!(out.contains("[[monitors]]\nname = \"main\"\nmatch = { name = \"DELL\" }\nworkspaces = ["), "{out}");
        assert!(out.contains("{ name = \"web\" }"));
    }

    #[test]
    fn element_subtables_survive_reorder() {
        let text = "[[rules]]\nexe = \"a.exe\"\n[rules.geometry]\nwidth = 10\nheight = 10\n\n[[rules]]\nexe = \"b.exe\"\n\n[x]\ny = 1\n";
        let out = edit(text, |t| {
            t.get_mut("rules").unwrap().as_array_mut().unwrap().swap(0, 1);
        });
        let back: Table = toml::from_str(&out).unwrap();
        assert_eq!(back["rules"][0]["exe"].as_str(), Some("b.exe"));
        assert_eq!(back["rules"][1]["geometry"]["width"].as_integer(), Some(10));
        assert!(out.contains("[rules.geometry]"), "{out}");
    }

    #[test]
    fn inline_table_patch() {
        let text = "[[monitors]]\nmatch = { name = \"DELL\", index = 0 }  # main\n";
        let out = edit(text, |t| {
            set(t, &p("monitors[0].match.name"), Value::String("LG".into())).unwrap();
            remove(t, &p("monitors[0].match.index"));
            set(t, &p("monitors[0].match.serial"), Value::String("123".into())).unwrap();
        });
        assert!(out.contains("match = { name = \"LG\", serial = \"123\" }  # main"), "{out}");
    }

    #[test]
    fn type_change_and_empty_tables() {
        let out = edit(COMMENTED, |t| {
            set(t, &p("rules[2].class"), toml::from_str::<Table>("x = { contains = \"Task\" }").unwrap()["x"].clone())
                .unwrap();
            t.insert("layouts".into(), Value::Table(Table::new()));
        });
        assert!(out.contains("class = { contains = \"Task\" }"), "{out}");
        assert!(!out.contains("[layouts]"));
    }

    #[test]
    fn crlf_and_dotted_keys() {
        let text = "general.resize_delta = 5\r\n[bar]\r\nheight = 30\r\n";
        let out = edit(text, |t| {
            set(t, &p("general.focus_follows_mouse"), Value::Boolean(true)).unwrap();
            set(t, &p("bar.height"), Value::Integer(40)).unwrap();
        });
        let back: Table = toml::from_str(&out).unwrap();
        assert_eq!(back["general"]["focus_follows_mouse"].as_bool(), Some(true));
        assert_eq!(back["bar"]["height"].as_integer(), Some(40));
        assert!(out.contains("general.resize_delta = 5"), "{out}");
    }

    #[test]
    fn hint_controls_new_table_style() {
        let text = "[bar]\nenabled = true\n";
        let mut to: Table = toml::from_str(text).unwrap();
        set(&mut to, &p("bar.widgets.clock.format"), Value::String("%H".into())).unwrap();
        let hint = |path: &KeyPath| (path.to_string().starts_with("bar.widgets")).then_some(Style::Standard);
        let out = render(text, &to, &hint).unwrap();
        assert!(out.contains("[bar.widgets.clock]\nformat = \"%H\"\n"), "{out}");
    }

    #[test]
    fn alignment() {
        let v = |s: &str| Value::String(s.into());
        assert_eq!(align(&[v("a"), v("b")], &[v("b"), v("a")]), vec![Op::Keep(1), Op::Keep(0)]);
        assert_eq!(align(&[v("a"), v("b")], &[v("a"), v("c")]), vec![Op::Keep(0), Op::Patch(1, 1)]);
        assert_eq!(align(&[v("a")], &[v("a"), v("c")]), vec![Op::Keep(0), Op::New(1)]);
        let t = |s: &str| toml::from_str::<Table>(s).map(Value::Table).unwrap();
        // The modified table is paired with the most similar old one, not the first free one.
        let from = [t("a = 1\nb = 1"), t("a = 2\nb = 2"), t("a = 3\nb = 3")];
        let to = [t("a = 1\nb = 1"), t("a = 3\nb = 9")];
        assert_eq!(align(&from, &to), vec![Op::Keep(0), Op::Patch(2, 1)]);
    }

    #[test]
    fn invalid_input_is_reported() {
        assert!(matches!(render("a = ", &Table::new(), &no_hint), Err(PatchError::Parse(_))));
    }
}
