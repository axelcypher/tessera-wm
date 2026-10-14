//! Helpers for TOML value trees (`toml::Table` / `toml::Value`): access by [`KeyPath`],
//! structural diffs, normalisation and conversion from/to JSON (the schema's default values are
//! JSON).

use toml::{Table, Value};

use crate::keypath::{KeyPath, Seg};

/// Why a value could not be stored.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SetError {
    /// The root itself cannot be replaced by a non-table value.
    #[error("the configuration root must be a table")]
    Root,
    /// An intermediate value has the wrong type (e.g. a key into an array).
    #[error("'{0}' is not a table or array that can contain this value")]
    TypeMismatch(String),
    /// An array index is out of range.
    #[error("index out of range at '{0}'")]
    OutOfRange(String),
}

fn child<'a>(v: &'a Value, seg: &Seg) -> Option<&'a Value> {
    match (v, seg) {
        (Value::Table(t), Seg::Key(k)) => t.get(k),
        (Value::Array(a), Seg::Index(i)) => a.get(*i),
        _ => None,
    }
}

fn child_mut<'a>(v: &'a mut Value, seg: &Seg) -> Option<&'a mut Value> {
    match (v, seg) {
        (Value::Table(t), Seg::Key(k)) => t.get_mut(k),
        (Value::Array(a), Seg::Index(i)) => a.get_mut(*i),
        _ => None,
    }
}

/// The value at `path` (`None` for the root or a missing value).
#[must_use]
pub fn get<'a>(root: &'a Table, path: &KeyPath) -> Option<&'a Value> {
    let (first, rest) = path.segments().split_first()?;
    let Seg::Key(k) = first else { return None };
    let mut cur = root.get(k)?;
    for seg in rest {
        cur = child(cur, seg)?;
    }
    Some(cur)
}

/// Mutable access to the value at `path`.
pub fn get_mut<'a>(root: &'a mut Table, path: &KeyPath) -> Option<&'a mut Value> {
    let (first, rest) = path.segments().split_first()?;
    let Seg::Key(k) = first else { return None };
    let mut cur = root.get_mut(k)?;
    for seg in rest {
        cur = child_mut(cur, seg)?;
    }
    Some(cur)
}

/// Stores `value` at `path`, creating missing intermediate tables. Array elements must exist
/// (an index equal to the length appends).
pub fn set(root: &mut Table, path: &KeyPath, value: Value) -> Result<(), SetError> {
    let segs = path.segments();
    let Some((last, parents)) = segs.split_last() else { return Err(SetError::Root) };
    let mut cur: &mut Value = match parents.split_first() {
        None => {
            let Seg::Key(k) = last else { return Err(SetError::Root) };
            root.insert(k.clone(), value);
            return Ok(());
        }
        Some((Seg::Key(k), _)) => root.entry(k.clone()).or_insert_with(|| Value::Table(Table::new())),
        Some((Seg::Index(_), _)) => return Err(SetError::Root),
    };
    for (i, seg) in parents.iter().enumerate().skip(1) {
        let here = KeyPath::from_segments(&segs[..=i]);
        cur = match (cur, seg) {
            (Value::Table(t), Seg::Key(k)) => t.entry(k.clone()).or_insert_with(|| Value::Table(Table::new())),
            (Value::Array(a), Seg::Index(n)) => a.get_mut(*n).ok_or_else(|| SetError::OutOfRange(here.to_string()))?,
            _ => return Err(SetError::TypeMismatch(here.to_string())),
        };
    }
    match (cur, last) {
        (Value::Table(t), Seg::Key(k)) => {
            t.insert(k.clone(), value);
            Ok(())
        }
        (Value::Array(a), Seg::Index(n)) if *n < a.len() => {
            a[*n] = value;
            Ok(())
        }
        (Value::Array(a), Seg::Index(n)) if *n == a.len() => {
            a.push(value);
            Ok(())
        }
        (Value::Array(_), Seg::Index(_)) => Err(SetError::OutOfRange(path.to_string())),
        _ => Err(SetError::TypeMismatch(path.parent().unwrap_or_default().to_string())),
    }
}

/// Removes the value at `path` (table key or array element) and returns it.
pub fn remove(root: &mut Table, path: &KeyPath) -> Option<Value> {
    let parent = path.parent()?;
    match path.last()? {
        Seg::Key(k) if parent.is_root() => root.remove(k),
        Seg::Key(k) => match get_mut(root, &parent)? {
            Value::Table(t) => t.remove(k),
            _ => None,
        },
        Seg::Index(i) => match get_mut(root, &parent)? {
            Value::Array(a) if *i < a.len() => Some(a.remove(*i)),
            _ => None,
        },
    }
}

/// Renames a key of the table at `table_path` in place (the key keeps its position).
/// Returns `false` if the old key does not exist or the new key is already taken.
pub fn rename_key(root: &mut Table, table_path: &KeyPath, old: &str, new: &str) -> bool {
    let table = if table_path.is_root() {
        root
    } else {
        match get_mut(root, table_path) {
            Some(Value::Table(t)) => t,
            _ => return false,
        }
    };
    if !table.contains_key(old) || (old != new && table.contains_key(new)) {
        return false;
    }
    let entries: Vec<(String, Value)> = std::mem::take(table).into_iter().collect();
    for (k, v) in entries {
        if k == old {
            table.insert(new.to_owned(), v);
        } else {
            table.insert(k, v);
        }
    }
    true
}

impl KeyPath {
    /// A path from raw segments.
    #[must_use]
    pub fn from_segments(segs: &[Seg]) -> Self {
        let mut p = Self::root();
        for s in segs {
            p = match s {
                Seg::Key(k) => p.key(k.clone()),
                Seg::Index(i) => p.index(*i),
            };
        }
        p
    }
}

/// Whether two values are the same configuration value. Unlike `==`, a float that is not a
/// number (`nan`, which TOML allows) is the same as itself: otherwise a file containing `nan`
/// would never be "unchanged" and could not be verified after saving. Tables compare their keys
/// in any order.
#[must_use]
pub fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Float(x), Value::Float(y)) => x == y || (x.is_nan() && y.is_nan()),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(a, b)| same(a, b)),
        (Value::Table(x), Value::Table(y)) => same_table(x, y),
        _ => a == b,
    }
}

/// [`same`] for tables.
#[must_use]
pub fn same_table(a: &Table, b: &Table) -> bool {
    a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|w| same(v, w)))
}

/// One difference between two tables.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    /// Where the difference is. Tables are compared key by key; any other value (including
    /// arrays) is compared as a whole.
    pub path: KeyPath,
    /// The new value, `None` if the key was removed.
    pub value: Option<Value>,
}

/// The differences that turn `from` into `to` (values compared with [`same`]).
#[must_use]
pub fn diff(from: &Table, to: &Table) -> Vec<Change> {
    fn go(from: &Table, to: &Table, prefix: &KeyPath, out: &mut Vec<Change>) {
        for (k, a) in from {
            let path = prefix.key(k.clone());
            match (a, to.get(k)) {
                (_, None) => out.push(Change { path, value: None }),
                (Value::Table(x), Some(Value::Table(y))) => go(x, y, &path, out),
                (a, Some(b)) if !same(a, b) => out.push(Change { path, value: Some(b.clone()) }),
                _ => {}
            }
        }
        for (k, b) in to {
            if !from.contains_key(k) {
                out.push(Change { path: prefix.key(k.clone()), value: Some(b.clone()) });
            }
        }
    }
    let mut out = Vec::new();
    go(from, to, &KeyPath::root(), &mut out);
    out
}

/// Applies changes produced by [`diff`]. Changes whose parent no longer exists as a table are
/// applied by creating it; changes that cannot be applied are returned.
pub fn apply(root: &mut Table, changes: &[Change]) -> Vec<Change> {
    let mut failed = Vec::new();
    for c in changes {
        match &c.value {
            Some(v) => {
                if set(root, &c.path, v.clone()).is_err() {
                    failed.push(c.clone());
                }
            }
            None => {
                remove(root, &c.path);
            }
        }
    }
    failed
}

/// Removes empty tables stored under table keys (recursively). Empty tables are equivalent to
/// missing ones for the configuration (every section has defaults); array elements are kept.
#[must_use]
pub fn normalized(table: &Table) -> Table {
    fn norm_value(v: &Value) -> Value {
        match v {
            Value::Table(t) => Value::Table(norm_table(t)),
            Value::Array(a) => Value::Array(a.iter().map(norm_value).collect()),
            other => other.clone(),
        }
    }
    fn norm_table(t: &Table) -> Table {
        let mut out = Table::new();
        for (k, v) in t {
            let n = norm_value(v);
            if matches!(&n, Value::Table(x) if x.is_empty()) {
                continue;
            }
            out.insert(k.clone(), n);
        }
        out
    }
    norm_table(table)
}

/// All leaf paths of a table (tables are descended, everything else is a leaf).
#[must_use]
pub fn leaves(table: &Table) -> Vec<(KeyPath, &Value)> {
    fn go<'a>(t: &'a Table, prefix: &KeyPath, out: &mut Vec<(KeyPath, &'a Value)>) {
        for (k, v) in t {
            let p = prefix.key(k.clone());
            match v {
                Value::Table(inner) if !inner.is_empty() => go(inner, &p, out),
                _ => out.push((p, v)),
            }
        }
    }
    let mut out = Vec::new();
    go(table, &KeyPath::root(), &mut out);
    out
}

/// Converts a JSON value (e.g. a schema default) to TOML. `null` has no TOML equivalent.
#[must_use]
pub fn from_json(v: &serde_json::Value) -> Option<Value> {
    Some(match v {
        serde_json::Value::Null => return None,
        serde_json::Value::Bool(b) => Value::Boolean(*b),
        serde_json::Value::Number(n) => match n.as_i64() {
            Some(i) => Value::Integer(i),
            None => Value::Float(n.as_f64()?),
        },
        serde_json::Value::String(s) => Value::String(s.clone()),
        serde_json::Value::Array(a) => Value::Array(a.iter().filter_map(from_json).collect()),
        serde_json::Value::Object(o) => {
            let mut t = Table::new();
            for (k, v) in o {
                if let Some(v) = from_json(v) {
                    t.insert(k.clone(), v);
                }
            }
            Value::Table(t)
        }
    })
}

/// Converts a TOML value to JSON.
#[must_use]
pub fn to_json(v: &Value) -> serde_json::Value {
    match v {
        Value::String(s) => serde_json::Value::String(s.clone()),
        Value::Integer(i) => serde_json::Value::from(*i),
        Value::Float(f) => serde_json::Number::from_f64(*f).map_or(serde_json::Value::Null, serde_json::Value::Number),
        Value::Boolean(b) => serde_json::Value::Bool(*b),
        Value::Datetime(d) => serde_json::Value::String(d.to_string()),
        Value::Array(a) => serde_json::Value::Array(a.iter().map(to_json).collect()),
        Value::Table(t) => serde_json::Value::Object(t.iter().map(|(k, v)| (k.clone(), to_json(v))).collect()),
    }
}

/// A number as `f64` (integers are converted).
#[must_use]
pub fn as_f64(v: &Value) -> Option<f64> {
    match v {
        Value::Float(f) => Some(*f),
        Value::Integer(i) => Some(*i as f64),
        _ => None,
    }
}

/// A short, single line rendering of a value for summaries and tooltips.
#[must_use]
pub fn display_short(v: &Value) -> String {
    let text = match v {
        Value::String(s) => s.clone(),
        other => to_inline(other),
    };
    let mut out: String = text.chars().take(80).collect();
    if text.chars().count() > 80 {
        out.push('…');
    }
    out
}

/// Parses a TOML value written in inline syntax (`"text"`, `42`, `[1, 2]`, `{ a = 1 }`).
pub fn parse_inline(text: &str) -> Result<Value, String> {
    let doc = format!("v = {text}");
    let mut t: Table = toml::from_str(&doc).map_err(|e| e.message().to_owned())?;
    t.remove("v").ok_or_else(|| "no value".to_owned())
}

/// Renders a value in inline TOML syntax (inverse of [`parse_inline`]).
#[must_use]
pub fn to_inline(v: &Value) -> String {
    crate::patch::to_edit_value(v).to_string().trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(text: &str) -> Table {
        toml::from_str(text).unwrap()
    }

    #[test]
    fn get_set_remove() {
        let mut t = table("[general]\nresize_delta = 10\n[[monitors]]\nworkspaces = [{ name = \"a\" }]\n");
        assert_eq!(get(&t, &KeyPath::parse("general.resize_delta")), Some(&Value::Integer(10)));
        assert_eq!(get(&t, &KeyPath::parse("monitors[0].workspaces[0].name")), Some(&Value::String("a".into())));
        assert!(get(&t, &KeyPath::parse("monitors[1]")).is_none());
        assert!(get(&t, &KeyPath::root()).is_none());

        set(&mut t, &KeyPath::parse("border.colors.single"), Value::String("#fff".into())).unwrap();
        assert_eq!(get(&t, &KeyPath::parse("border.colors.single")).unwrap().as_str(), Some("#fff"));
        set(&mut t, &KeyPath::parse("monitors[0].workspaces[1]"), Value::Table(Table::new())).unwrap();
        assert_eq!(get(&t, &KeyPath::parse("monitors[0].workspaces")).unwrap().as_array().unwrap().len(), 2);
        assert!(matches!(
            set(&mut t, &KeyPath::parse("monitors[0].workspaces[5]"), Value::Integer(1)),
            Err(SetError::OutOfRange(_))
        ));
        assert!(matches!(
            set(&mut t, &KeyPath::parse("general.resize_delta.x"), Value::Integer(1)),
            Err(SetError::TypeMismatch(_))
        ));
        assert_eq!(remove(&mut t, &KeyPath::parse("general.resize_delta")), Some(Value::Integer(10)));
        assert!(remove(&mut t, &KeyPath::parse("general.resize_delta")).is_none());
        assert!(remove(&mut t, &KeyPath::parse("monitors[0].workspaces[1]")).is_some());
        assert!(remove(&mut t, &KeyPath::parse("monitors")).is_some());
        assert!(!t.contains_key("monitors"));
    }

    #[test]
    fn rename_keeps_position() {
        let mut t =
            table("[hotkeys.bindings]\n\"alt+a\" = \"close\"\n\"alt+b\" = \"minimize\"\n\"alt+c\" = \"retile\"\n");
        let p = KeyPath::parse("hotkeys.bindings");
        assert!(rename_key(&mut t, &p, "alt+b", "alt+x"));
        let keys: Vec<&String> = get(&t, &p).unwrap().as_table().unwrap().keys().collect();
        assert_eq!(keys, ["alt+a", "alt+x", "alt+c"]);
        assert!(!rename_key(&mut t, &p, "alt+a", "alt+c"), "target exists");
        assert!(!rename_key(&mut t, &p, "missing", "x"));
    }

    #[test]
    fn diff_and_apply() {
        let a = table("[a]\nx = 1\ny = [1, 2]\n[b]\nz = true\n");
        let b = table("[a]\nx = 2\ny = [1, 2]\nw = \"new\"\n");
        let changes = diff(&a, &b);
        let paths: Vec<String> = changes.iter().map(|c| c.path.to_string()).collect();
        assert_eq!(paths, ["a.x", "a.w", "b"]);
        let mut c = a.clone();
        assert!(apply(&mut c, &changes).is_empty());
        assert_eq!(c, b);
    }

    #[test]
    fn nan_is_the_same_as_itself() {
        let a = table("x = nan\ny = [1.5, nan]\n[t]\nz = -nan\nw = 0.0\n");
        let b = table("[t]\nw = -0.0\nz = nan\n\n[root]\n");
        assert!(same_table(&a, &a.clone()));
        assert!(diff(&a, &a.clone()).is_empty());
        assert!(!same_table(&a, &b));
        assert!(same(&a["t"], &b["t"]), "nan in any sign, 0.0 and -0.0 compare like numbers");
        assert!(!same(&Value::Float(f64::NAN), &Value::Float(1.0)));
        assert!(!same(&Value::Float(1.0), &Value::Integer(1)));
    }

    #[test]
    fn normalisation_drops_empty_tables_only() {
        let t = table("[a]\n[b]\nx = 1\n[c.d]\n[[e]]\n");
        let n = normalized(&t);
        assert!(!n.contains_key("a"));
        assert!(n.contains_key("b"));
        assert!(!n.contains_key("c"), "nested empty tables collapse");
        assert_eq!(n["e"].as_array().unwrap().len(), 1, "array elements are kept");
    }

    #[test]
    fn json_conversion() {
        let j = serde_json::json!({ "a": 1, "b": 1.5, "c": [true, null], "d": { "e": "x" }, "f": null });
        let v = from_json(&j).unwrap();
        let t = v.as_table().unwrap();
        assert_eq!(t["a"], Value::Integer(1));
        assert_eq!(t["b"], Value::Float(1.5));
        assert_eq!(t["c"].as_array().unwrap().len(), 1);
        assert!(!t.contains_key("f"));
        assert_eq!(to_json(&v)["d"]["e"], "x");
    }

    #[test]
    fn inline_syntax() {
        assert_eq!(parse_inline("42").unwrap(), Value::Integer(42));
        assert_eq!(parse_inline("{ a = 1, b = [\"x\"] }").unwrap().as_table().unwrap().len(), 2);
        assert!(parse_inline("{ a = ").is_err());
        let v = parse_inline("{ name = \"web\", layout = \"rows\" }").unwrap();
        assert_eq!(parse_inline(&to_inline(&v)).unwrap(), v);
        assert_eq!(display_short(&Value::String("x".into())), "x");
        assert!(display_short(&parse_inline("[1, 2]").unwrap()).contains('1'));
    }
}
