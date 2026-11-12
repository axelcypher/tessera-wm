//! Field descriptors derived from the JSON schema of `tessera.toml` (`tesserac schema`).
//!
//! The generic editor renders every value from these descriptors, so keys that are added or
//! renamed in the configuration crate are editable without changes here. The same descriptors
//! power a structural check of the user file that reports unknown keys and wrong types with
//! their exact path (the configuration loader only reports the first such error, without a
//! path).

use serde_json::Value as Json;
use toml::{Table, Value};

use crate::keypath::{KeyPath, Seg};
use crate::validation::Problem;
use crate::value::from_json;

/// The parsed schema.
#[derive(Debug, Clone)]
pub struct Schema {
    root: Json,
}

/// A schema node: the schema as written at a place (`outer`, which carries the description and
/// default of a field) and the resolved definition (`target`).
#[derive(Debug, Clone, Copy)]
pub struct Node<'a> {
    schema: &'a Schema,
    outer: &'a Json,
    target: &'a Json,
    /// The `null` alternative of a `["x", "null"]` type was already handled.
    non_null: bool,
}

/// One allowed value of an enumeration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnumOption<'a> {
    /// The value as written in the file.
    pub value: &'a str,
    /// Its documentation.
    pub description: Option<&'a str>,
}

/// The shape of a value.
#[derive(Debug, Clone)]
pub enum Kind<'a> {
    /// `true` / `false`.
    Bool,
    /// An integer within an optional range.
    Integer {
        /// Smallest allowed value.
        min: Option<i64>,
        /// Largest allowed value.
        max: Option<i64>,
    },
    /// A floating point number within an optional range.
    Number {
        /// Smallest allowed value.
        min: Option<f64>,
        /// Largest allowed value.
        max: Option<f64>,
    },
    /// Free text.
    String,
    /// One of a fixed set of strings; `open` allows other strings matching a pattern (e.g.
    /// `custom:<name>` layouts).
    Enum {
        /// The allowed values.
        options: Vec<EnumOption<'a>>,
        /// Pattern of additionally allowed strings.
        open: Option<&'a str>,
    },
    /// A table with known keys (`fields`) and/or arbitrary keys (`extra`).
    Object {
        /// Known keys in schema order.
        fields: Vec<(&'a str, Node<'a>)>,
        /// Schema of other keys (a map), `None` if other keys are not allowed.
        extra: Option<Node<'a>>,
        /// Keys that must be present.
        required: Vec<&'a str>,
    },
    /// A list.
    Array(Node<'a>),
    /// A value that may be absent.
    Optional(Node<'a>),
    /// One of several shapes.
    Union(Vec<Node<'a>>),
    /// Anything.
    Any,
}

const MAX_REF_DEPTH: usize = 16;

impl Schema {
    /// Wraps a parsed JSON schema.
    #[must_use]
    pub fn new(root: Json) -> Self {
        Self { root }
    }

    /// The node of the whole document.
    #[must_use]
    pub fn root(&self) -> Node<'_> {
        self.node(&self.root)
    }

    fn node<'a>(&'a self, json: &'a Json) -> Node<'a> {
        Node { schema: self, outer: json, target: self.resolve(json), non_null: false }
    }

    fn resolve<'a>(&'a self, mut v: &'a Json) -> &'a Json {
        for _ in 0..MAX_REF_DEPTH {
            let Some(r) = v.get("$ref").and_then(Json::as_str) else { return v };
            let Some(name) = r.strip_prefix("#/$defs/") else { return v };
            match self.root.get("$defs").and_then(|d| d.get(name)) {
                Some(next) => v = next,
                None => return v,
            }
        }
        v
    }

    /// The node describing the value at `path`. `values` (the current values) resolves which
    /// alternative of a union applies.
    #[must_use]
    pub fn node_at(&self, path: &KeyPath, values: Option<&Table>) -> Option<Node<'_>> {
        let mut node = self.root();
        let mut value: Option<&Value> = None;
        for (i, seg) in path.segments().iter().enumerate() {
            let next_value = match (i, seg) {
                (0, Seg::Key(k)) => values.and_then(|t| t.get(k)),
                (_, Seg::Key(k)) => value.and_then(|v| v.get(k)),
                (_, Seg::Index(n)) => value.and_then(|v| v.as_array()).and_then(|a| a.get(*n)),
            };
            node = node.child(seg, value)?;
            value = next_value;
        }
        Some(node)
    }

    /// Whether the table holding the value at `path` lists its key as required (the schema's
    /// `required`), e.g. `name` and `backend` of an RGB device. `values` as in [`Self::node_at`].
    #[must_use]
    pub fn is_required(&self, path: &KeyPath, values: Option<&Table>) -> bool {
        let (Some(parent), Some(Seg::Key(key))) = (path.parent(), path.last()) else { return false };
        let Some(node) = self.node_at(&parent, values) else { return false };
        matches!(node.non_null().kind(), Kind::Object { required, .. } if required.contains(&key.as_str()))
    }

    /// Structural check of the user file: unknown keys, wrong types, values out of range,
    /// unparsable commands. Paths are exact.
    #[must_use]
    pub fn check(&self, user: &Table) -> Vec<Problem> {
        let found = self.check_parts(user);
        found.structure.into_iter().chain(found.ranges).collect()
    }

    /// [`Schema::check`], with the numbers outside the range the schema declares for them (but
    /// of the right type) apart: the configuration loads with them, and its validation reports
    /// them as well, together with its other findings.
    #[must_use]
    pub fn check_parts(&self, user: &Table) -> Findings {
        let mut out = Findings::default();
        check_object(self.root(), user, &KeyPath::root(), &mut out);
        out
    }
}

/// The findings of the structural check ([`Schema::check_parts`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Findings {
    /// Unknown keys, wrong types, unknown values: the configuration does not load.
    pub structure: Vec<Problem>,
    /// Numbers outside the range the schema declares.
    pub ranges: Vec<Problem>,
}

impl Findings {
    fn len(&self) -> usize {
        self.structure.len() + self.ranges.len()
    }

    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn push(&mut self, p: Problem) {
        self.structure.push(p);
    }
}

fn is_null_schema(v: &Json) -> bool {
    v.get("type").and_then(Json::as_str) == Some("null")
}

fn int_range(format: Option<&str>) -> (Option<i64>, Option<i64>) {
    match format {
        Some("uint8") => (Some(0), Some(i64::from(u8::MAX))),
        Some("int8") => (Some(i64::from(i8::MIN)), Some(i64::from(i8::MAX))),
        Some("uint16") => (Some(0), Some(i64::from(u16::MAX))),
        Some("int16") => (Some(i64::from(i16::MIN)), Some(i64::from(i16::MAX))),
        Some("uint32") => (Some(0), Some(i64::from(u32::MAX))),
        Some("int32") => (Some(i64::from(i32::MIN)), Some(i64::from(i32::MAX))),
        Some("uint" | "uint64" | "uint128" | "usize") => (Some(0), None),
        _ => (None, None),
    }
}

impl<'a> Node<'a> {
    fn with(&self, json: &'a Json) -> Self {
        self.schema.node(json)
    }

    fn obj(&self, key: &str) -> Option<&'a Json> {
        self.target.get(key)
    }

    /// The documentation of the field (falls back to the documentation of its type).
    #[must_use]
    pub fn description(&self) -> Option<&'a str> {
        self.outer
            .get("description")
            .or_else(|| self.target.get("description"))
            .and_then(Json::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }

    /// The default value declared in the schema.
    #[must_use]
    pub fn default(&self) -> Option<&'a Json> {
        self.outer.get("default").or_else(|| self.target.get("default"))
    }

    /// Name of the referenced type definition (e.g. `Color`, `Layout`, `Command`).
    #[must_use]
    pub fn type_name(&self) -> Option<&'a str> {
        let name = |v: &'a Json| v.get("$ref").and_then(Json::as_str).and_then(|r| r.strip_prefix("#/$defs/"));
        if let Some(n) = name(self.outer) {
            return Some(n);
        }
        // `anyOf: [{ $ref }, { type: null }]` (optional reference).
        match self.kind() {
            Kind::Optional(inner) => inner.type_name(),
            _ => None,
        }
    }

    fn enum_options(&self) -> Option<Vec<EnumOption<'a>>> {
        if let Some(values) = self.obj("enum").and_then(Json::as_array) {
            let opts: Vec<EnumOption<'a>> =
                values.iter().filter_map(Json::as_str).map(|value| EnumOption { value, description: None }).collect();
            return (!opts.is_empty()).then_some(opts);
        }
        if let Some(value) = self.obj("const").and_then(Json::as_str) {
            let description = self.target.get("description").and_then(Json::as_str);
            return Some(vec![EnumOption { value, description }]);
        }
        let alts = self.obj("oneOf").or_else(|| self.obj("anyOf")).and_then(Json::as_array)?;
        let mut out = Vec::new();
        for a in alts {
            out.extend(self.with(a).enum_options()?);
        }
        Some(out)
    }

    fn string_pattern(&self) -> Option<&'a str> {
        let t = self.target;
        let is_string = t.get("type").is_none_or(|ty| ty.as_str() == Some("string"));
        if is_string && t.get("enum").is_none() && t.get("const").is_none() {
            t.get("pattern").and_then(Json::as_str)
        } else {
            None
        }
    }

    /// The shape of the value.
    #[must_use]
    pub fn kind(&self) -> Kind<'a> {
        let t = self.target;
        if !t.is_object() {
            return Kind::Any;
        }
        if !self.non_null
            && let Some(types) = t.get("type").and_then(Json::as_array)
            && types.iter().any(|x| x.as_str() == Some("null"))
        {
            return Kind::Optional(Node { non_null: true, ..*self });
        }
        if let Some(alts) = t.get("anyOf").or_else(|| t.get("oneOf")).and_then(Json::as_array) {
            let (nulls, others): (Vec<&Json>, Vec<&Json>) = alts.iter().partition(|a| is_null_schema(a));
            let others: Vec<Node<'a>> = others.into_iter().map(|a| self.with(a)).collect();
            if !nulls.is_empty() && others.len() == 1 && !self.non_null {
                return Kind::Optional(others[0]);
            }
            let mut options = Vec::new();
            let mut open = None;
            let mut enum_like = true;
            for a in &others {
                match a.enum_options() {
                    Some(o) => options.extend(o),
                    None => match a.string_pattern() {
                        Some(p) if open.is_none() => open = Some(p),
                        _ => enum_like = false,
                    },
                }
            }
            if enum_like && !options.is_empty() {
                return Kind::Enum { options, open };
            }
            return Kind::Union(others);
        }
        if let Some(options) = self.enum_options() {
            return Kind::Enum { options, open: None };
        }
        let ty = match t.get("type") {
            Some(Json::String(s)) => Some(s.as_str()),
            Some(Json::Array(a)) => a.iter().filter_map(Json::as_str).find(|s| *s != "null"),
            _ => None,
        };
        match ty {
            Some("boolean") => Kind::Bool,
            Some("integer") => {
                let (fmin, fmax) = int_range(t.get("format").and_then(Json::as_str));
                let min = t.get("minimum").and_then(Json::as_f64).map(|v| v.ceil() as i64).or(fmin);
                let max = t.get("maximum").and_then(Json::as_f64).map(|v| v.floor() as i64).or(fmax);
                Kind::Integer { min, max }
            }
            Some("number") => Kind::Number {
                min: t.get("minimum").and_then(Json::as_f64),
                max: t.get("maximum").and_then(Json::as_f64),
            },
            Some("string") => Kind::String,
            Some("array") => Kind::Array(t.get("items").map_or_else(|| self.with(&Json::Bool(true)), |i| self.with(i))),
            Some("object") => self.object_kind(),
            _ if t.get("properties").is_some() || t.get("additionalProperties").is_some() => self.object_kind(),
            _ => Kind::Any,
        }
    }

    fn object_kind(&self) -> Kind<'a> {
        let t = self.target;
        let fields = t
            .get("properties")
            .and_then(Json::as_object)
            .map(|p| p.iter().map(|(k, v)| (k.as_str(), self.with(v))).collect())
            .unwrap_or_default();
        let extra = match t.get("additionalProperties") {
            None | Some(Json::Bool(false)) => None,
            Some(other) => Some(self.with(other)),
        };
        let required = t
            .get("required")
            .and_then(Json::as_array)
            .map(|r| r.iter().filter_map(Json::as_str).collect())
            .unwrap_or_default();
        Kind::Object { fields, extra, required }
    }

    /// The node without its optional wrapper.
    #[must_use]
    pub fn non_null(self) -> Self {
        match self.kind() {
            Kind::Optional(inner) => inner,
            _ => self,
        }
    }

    /// Whether this is a map (a table with arbitrary keys).
    #[must_use]
    pub fn is_map(&self) -> bool {
        matches!(self.non_null().kind(), Kind::Object { fields, extra: Some(_), .. } if fields.is_empty())
    }

    /// Whether the value has a compatible shape (used to pick the alternative of a union).
    #[must_use]
    pub fn matches(&self, v: &Value) -> bool {
        match self.kind() {
            Kind::Bool => v.is_bool(),
            Kind::Integer { .. } => v.is_integer(),
            Kind::Number { .. } => v.is_integer() || v.is_float(),
            Kind::String | Kind::Enum { .. } => v.is_str(),
            Kind::Object { .. } => v.is_table(),
            Kind::Array(_) => v.is_array(),
            Kind::Optional(inner) => inner.matches(v),
            Kind::Union(alts) => alts.iter().any(|a| a.matches(v)),
            Kind::Any => true,
        }
    }

    /// The node of a child value. `value` is the current value of this node (to resolve
    /// unions).
    #[must_use]
    pub fn child(&self, seg: &Seg, value: Option<&Value>) -> Option<Self> {
        match (self.kind(), seg) {
            (Kind::Optional(inner), _) => inner.child(seg, value),
            (Kind::Object { fields, extra, .. }, Seg::Key(k)) => {
                fields.iter().find(|(name, _)| *name == k).map(|(_, n)| *n).or(extra)
            }
            (Kind::Array(items), Seg::Index(_)) => Some(items),
            (Kind::Union(alts), _) => {
                let fitting: Vec<&Node<'a>> = match value {
                    Some(v) => alts.iter().filter(|a| a.matches(v)).collect(),
                    None => alts.iter().collect(),
                };
                fitting.into_iter().find_map(|a| a.child(seg, None))
            }
            (Kind::Any, _) => Some(*self),
            _ => None,
        }
    }

    /// A sensible value for a newly added element or an optional value that gets enabled.
    #[must_use]
    pub fn default_value(&self) -> Option<Value> {
        if let Some(v) = self.default().and_then(from_json) {
            return Some(v);
        }
        match self.type_name() {
            Some("Color") => return Some(Value::String("#ffffff".into())),
            Some("Command") => return Some(Value::String("retile".into())),
            _ => {}
        }
        Some(match self.kind() {
            Kind::Bool => Value::Boolean(false),
            Kind::Integer { min, .. } => Value::Integer(min.unwrap_or(0).max(0)),
            Kind::Number { min, .. } => Value::Float(min.unwrap_or(0.0).max(0.0)),
            Kind::String => Value::String(String::new()),
            Kind::Enum { options, .. } => {
                Value::String(options.first().map(|o| o.value.to_owned()).unwrap_or_default())
            }
            Kind::Object { fields, required, .. } => {
                let mut t = Table::new();
                for r in required {
                    if let Some((_, n)) = fields.iter().find(|(name, _)| *name == r)
                        && let Some(v) = n.default_value()
                    {
                        t.insert(r.to_owned(), v);
                    }
                }
                Value::Table(t)
            }
            Kind::Array(_) => Value::Array(Vec::new()),
            Kind::Optional(inner) => return inner.default_value(),
            Kind::Union(alts) => return alts.first().and_then(Node::default_value),
            Kind::Any => Value::String(String::new()),
        })
    }

    /// A short label of the shape (for union alternatives and messages).
    #[must_use]
    pub fn shape_label(&self) -> String {
        if let Some(d) = self.description() {
            let first = d.lines().next().unwrap_or(d).trim_end_matches('.');
            if first.len() <= 48 {
                return first.to_owned();
            }
        }
        if let Some(n) = self.type_name() {
            return n.to_owned();
        }
        match self.kind() {
            Kind::Bool => "true/false".into(),
            Kind::Integer { .. } => "number".into(),
            Kind::Number { .. } => "decimal number".into(),
            Kind::String => "text".into(),
            Kind::Enum { .. } => "choice".into(),
            Kind::Object { .. } => "table".into(),
            Kind::Array(_) => "list".into(),
            Kind::Optional(inner) => inner.shape_label(),
            Kind::Union(_) => "value".into(),
            Kind::Any => "any value".into(),
        }
    }
}

fn type_word(v: &Value) -> &'static str {
    match v {
        Value::String(_) => "text",
        Value::Integer(_) => "an integer",
        Value::Float(_) => "a decimal number",
        Value::Boolean(_) => "true/false",
        Value::Datetime(_) => "a date",
        Value::Array(_) => "a list",
        Value::Table(_) => "a table",
    }
}

fn check_object(node: Node<'_>, table: &Table, path: &KeyPath, out: &mut Findings) {
    let Kind::Object { fields, extra, required } = node.non_null().kind() else { return };
    for (k, v) in table {
        let child = path.key(k.clone());
        match fields.iter().find(|(name, _)| *name == k).map(|(_, n)| *n).or(extra) {
            Some(n) => check_value(n, v, &child, out),
            None => {
                let names: Vec<&str> = fields.iter().map(|(n, _)| *n).collect();
                let hint =
                    if names.len() <= 12 { format!(" (expected one of: {})", names.join(", ")) } else { String::new() };
                out.push(Problem::error(child, format!("unknown key '{k}'{hint}")));
            }
        }
    }
    for r in required {
        if !table.contains_key(r) {
            out.push(Problem::error(path.key(r), format!("'{r}' is required")));
        }
    }
}

fn check_value(node: Node<'_>, v: &Value, path: &KeyPath, out: &mut Findings) {
    let expected = |what: &str| Problem::error(path.clone(), format!("expected {what}, found {}", type_word(v)));
    match node.kind() {
        Kind::Optional(inner) => check_value(inner, v, path, out),
        Kind::Bool if !v.is_bool() => out.push(expected("true or false")),
        Kind::Integer { min, max } => match v.as_integer() {
            Some(i) if min.is_some_and(|m| i < m) || max.is_some_and(|m| i > m) => {
                let problem = Problem::error(
                    path.clone(),
                    format!(
                        "must be between {} and {} (is {i})",
                        min.map_or_else(|| "-∞".into(), |m| m.to_string()),
                        max.map_or_else(|| "∞".into(), |m| m.to_string())
                    ),
                );
                // Within the range of its type (`u32`, …) the value loads.
                let (tmin, tmax) = int_range(node.target.get("format").and_then(Json::as_str));
                if tmin.is_some_and(|m| i < m) || tmax.is_some_and(|m| i > m) {
                    out.push(problem);
                } else {
                    out.ranges.push(problem);
                }
            }
            Some(_) => {}
            None => out.push(expected("an integer")),
        },
        Kind::Number { .. } if !(v.is_integer() || v.is_float()) => out.push(expected("a number")),
        Kind::String if !v.is_str() => out.push(expected("text")),
        Kind::String => {
            if node.type_name() == Some("Command")
                && let Some(s) = v.as_str()
                && let Err(e) = tessera_core::Command::parse(s)
            {
                out.push(Problem::error(path.clone(), e.to_string()));
            }
        }
        Kind::Enum { options, open } => match v.as_str() {
            Some(s) if open.is_some() || options.iter().any(|o| o.value == s) => {}
            Some(s) => {
                let names: Vec<&str> = options.iter().map(|o| o.value).collect();
                out.push(Problem::error(
                    path.clone(),
                    format!("unknown value '{s}' (expected one of: {})", names.join(", ")),
                ));
            }
            None => out.push(expected("text")),
        },
        Kind::Array(items) => match v.as_array() {
            Some(a) => {
                for (i, e) in a.iter().enumerate() {
                    check_value(items, e, &path.index(i), out);
                }
            }
            None => out.push(expected("a list")),
        },
        Kind::Object { .. } => match v.as_table() {
            Some(t) => check_object(node, t, path, out),
            None => out.push(expected("a table")),
        },
        Kind::Union(alts) => {
            let fitting: Vec<Node<'_>> = alts.iter().copied().filter(|a| a.matches(v)).collect();
            if fitting.is_empty() {
                let labels: Vec<String> = alts.iter().map(Node::shape_label).collect();
                out.push(Problem::error(
                    path.clone(),
                    format!("found {}, expected one of: {}", type_word(v), labels.join(" | ")),
                ));
                return;
            }
            let mut best: Option<Findings> = None;
            for a in fitting {
                let mut found = Findings::default();
                check_value(a, v, path, &mut found);
                if found.is_empty() {
                    return;
                }
                if best.as_ref().is_none_or(|b| found.len() < b.len()) {
                    best = Some(found);
                }
            }
            let best = best.unwrap_or_default();
            out.structure.extend(best.structure);
            out.ranges.extend(best.ranges);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::config::schema_json;

    fn schema() -> Schema {
        Schema::new(schema_json())
    }

    fn kind_name(k: &Kind<'_>) -> &'static str {
        match k {
            Kind::Bool => "bool",
            Kind::Integer { .. } => "integer",
            Kind::Number { .. } => "number",
            Kind::String => "string",
            Kind::Enum { .. } => "enum",
            Kind::Object { .. } => "object",
            Kind::Array(_) => "array",
            Kind::Optional(_) => "optional",
            Kind::Union(_) => "union",
            Kind::Any => "any",
        }
    }

    fn kind_at(s: &Schema, path: &str) -> &'static str {
        kind_name(&s.node_at(&KeyPath::parse(path), None).unwrap().kind())
    }

    #[test]
    fn kinds_of_known_fields() {
        let s = schema();
        assert_eq!(kind_at(&s, "general.focus_follows_mouse"), "bool");
        assert_eq!(kind_at(&s, "general.resize_delta"), "integer");
        assert_eq!(kind_at(&s, "general.window_hiding"), "enum");
        assert_eq!(kind_at(&s, "bar.font_size"), "number");
        assert_eq!(kind_at(&s, "bar.font_family"), "string");
        assert_eq!(kind_at(&s, "general.default_workspaces"), "array");
        assert_eq!(kind_at(&s, "general.default_workspaces[0]"), "string");
        assert_eq!(kind_at(&s, "monitors[0].workspaces[1].layout"), "optional");
        assert_eq!(kind_at(&s, "monitors[0].workspaces[1].container_padding"), "optional");
        assert_eq!(kind_at(&s, "rules[0].exe"), "optional");
        assert_eq!(kind_at(&s, "hotkeys.bindings"), "object");
        assert_eq!(kind_at(&s, "hotkeys.bindings.\"alt+x\""), "union");
        assert_eq!(kind_at(&s, "bar.widgets.clock.format"), "optional");
        assert!(s.node_at(&KeyPath::parse("general.nope"), None).is_none());
    }

    #[test]
    fn enums_ranges_and_types() {
        let s = schema();
        let Kind::Enum { options, open } = s.node_at(&KeyPath::parse("layout.default"), None).unwrap().kind() else {
            panic!("layout is an enum");
        };
        assert!(options.iter().any(|o| o.value == "bsp"));
        assert_eq!(open, Some("^custom:.+$"));
        let hiding = s.node_at(&KeyPath::parse("general.window_hiding"), None).unwrap();
        let Kind::Enum { options, .. } = hiding.kind() else { panic!() };
        assert!(options.iter().all(|o| o.description.is_some()), "oneOf options carry descriptions");
        let Kind::Integer { min, max } = s.node_at(&KeyPath::parse("transparency.alpha"), None).unwrap().kind() else {
            panic!()
        };
        assert_eq!((min, max), (Some(0), Some(255)));
        assert_eq!(s.node_at(&KeyPath::parse("border.colors.single"), None).unwrap().type_name(), Some("Color"));
        assert_eq!(s.node_at(&KeyPath::parse("rules[0].geometry"), None).unwrap().type_name(), Some("Geometry"));
        assert_eq!(s.node_at(&KeyPath::parse("scratchpad.width"), None).unwrap().type_name(), Some("Length"));
        assert!(s.node_at(&KeyPath::parse("bar.widgets"), None).unwrap().is_map());
        assert!(!s.node_at(&KeyPath::parse("bar"), None).unwrap().is_map());
        let d = s.node_at(&KeyPath::parse("general.focus_follows_mouse"), None).unwrap();
        assert!(d.description().unwrap().contains("mouse"));
        assert_eq!(d.default_value(), Some(Value::Boolean(false)));
    }

    #[test]
    fn unions_follow_the_value() {
        let s = schema();
        let values: Table = toml::from_str("[[rules]]\nexe = { contains = \"x\" }\n").unwrap();
        let n = s.node_at(&KeyPath::parse("rules[0].exe.contains"), Some(&values)).unwrap();
        assert_eq!(kind_name(&n.kind()), "optional");
        let wm = s.node_at(&KeyPath::parse("wallpaper.monitors[0]"), None).unwrap();
        let v = wm.default_value().unwrap();
        // `monitor` is required; `wallpaper` is optional (an entry may set only `span`).
        assert!(v.get("monitor").is_some() && v.get("wallpaper").is_none(), "required fields are filled: {v:?}");
    }

    #[test]
    fn structural_check() {
        let s = schema();
        let user: Table = toml::from_str(
            r#"
            [general]
            resize_delta = "big"
            unknown = 1
            [transparency]
            alpha = 300
            [hotkeys.bindings]
            "alt+h" = "focus nowhere"
            "alt+j" = ["focus down", "retile"]
            [[rules]]
            exe = 5
            [bar]
            monitors = "primary"
            [layout]
            default = "custom:wide"
            "#,
        )
        .unwrap();
        let problems = s.check(&user);
        let paths: Vec<String> = problems.iter().map(|p| p.path.to_string()).collect();
        assert!(paths.contains(&"general.resize_delta".to_owned()), "{problems:#?}");
        assert!(paths.contains(&"general.unknown".to_owned()));
        assert!(paths.contains(&"transparency.alpha".to_owned()));
        assert!(paths.contains(&"hotkeys.bindings.\"alt+h\"".to_owned()));
        assert!(paths.contains(&"rules[0].exe".to_owned()));
        assert_eq!(problems.len(), 5, "{problems:#?}");
        assert!(s.check(&toml::from_str(crate::backend::config::default_template()).unwrap()).is_empty());
    }

    /// A number outside the range the schema declares, but of the right type, loads: it is kept
    /// apart, so that the validation (which reports it as well) still runs.
    #[test]
    fn ranges_apart_from_structure() {
        let s = schema();
        let user: Table = toml::from_str("[general]\nresize_delta = 0\n[transparency]\nalpha = 300\n").unwrap();
        let found = s.check_parts(&user);
        let paths = |v: &[Problem]| v.iter().map(|p| p.path.to_string()).collect::<Vec<_>>();
        assert_eq!(paths(&found.ranges), ["general.resize_delta"], "1 to 2000, but an i32");
        assert_eq!(paths(&found.structure), ["transparency.alpha"], "a u8 cannot hold 300");
        assert_eq!(s.check(&user).len(), 2);
    }
}
