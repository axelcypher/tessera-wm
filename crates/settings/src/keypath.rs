//! Paths into the configuration tree, e.g. `monitors[0].workspaces[2].layout` or
//! `hotkeys.bindings."alt+h"`.
//!
//! The textual form is the one used by `tessera_config` diagnostics and policy locks, so paths
//! reported by the configuration crate can be matched against the fields of the editor.

use std::fmt;

/// One step of a [`KeyPath`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Seg {
    /// A key of a table.
    Key(String),
    /// An index into an array.
    Index(usize),
}

/// A path from the root of the configuration to a value.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct KeyPath(Vec<Seg>);

impl KeyPath {
    /// The root (empty path).
    #[must_use]
    pub const fn root() -> Self {
        Self(Vec::new())
    }

    /// Parses the textual form leniently: bare keys may contain any character except `.`, `[`
    /// and `"`; quoted keys use TOML basic string escapes for `\"` and `\\`. Malformed input
    /// never fails, it just yields the best effort segments.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let mut segs = Vec::new();
        let mut chars = text.trim().chars().peekable();
        let mut current = String::new();
        let mut has_current = false;
        while let Some(c) = chars.next() {
            match c {
                '.' => {
                    if has_current {
                        segs.push(Seg::Key(std::mem::take(&mut current)));
                        has_current = false;
                    }
                }
                '"' => {
                    while let Some(c) = chars.next() {
                        match c {
                            '\\' => {
                                if let Some(n) = chars.next() {
                                    current.push(n);
                                }
                            }
                            '"' => break,
                            c => current.push(c),
                        }
                    }
                    has_current = true;
                }
                '[' => {
                    if has_current {
                        segs.push(Seg::Key(std::mem::take(&mut current)));
                        has_current = false;
                    }
                    let mut digits = String::new();
                    for c in chars.by_ref() {
                        if c == ']' {
                            break;
                        }
                        digits.push(c);
                    }
                    match digits.trim().parse::<usize>() {
                        Ok(i) => segs.push(Seg::Index(i)),
                        Err(_) => segs.push(Seg::Key(digits.trim().trim_matches('"').to_owned())),
                    }
                }
                c => {
                    current.push(c);
                    has_current = true;
                }
            }
        }
        if has_current {
            segs.push(Seg::Key(current));
        }
        Self(segs)
    }

    /// A path made of table keys only.
    #[must_use]
    pub fn from_keys<S: AsRef<str>>(keys: &[S]) -> Self {
        Self(keys.iter().map(|k| Seg::Key(k.as_ref().to_owned())).collect())
    }

    /// This path extended by a table key.
    #[must_use]
    pub fn key(&self, key: impl Into<String>) -> Self {
        let mut v = self.0.clone();
        v.push(Seg::Key(key.into()));
        Self(v)
    }

    /// This path extended by an array index.
    #[must_use]
    pub fn index(&self, index: usize) -> Self {
        let mut v = self.0.clone();
        v.push(Seg::Index(index));
        Self(v)
    }

    /// The segments.
    #[must_use]
    pub fn segments(&self) -> &[Seg] {
        &self.0
    }

    /// Whether this is the root path.
    #[must_use]
    pub fn is_root(&self) -> bool {
        self.0.is_empty()
    }

    /// Number of segments.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether the path has no segments (same as [`KeyPath::is_root`]).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The path without its last segment (`None` for the root).
    #[must_use]
    pub fn parent(&self) -> Option<Self> {
        let (_, rest) = self.0.split_last()?;
        Some(Self(rest.to_vec()))
    }

    /// The last segment.
    #[must_use]
    pub fn last(&self) -> Option<&Seg> {
        self.0.last()
    }

    /// The last segment if it is a key.
    #[must_use]
    pub fn last_key(&self) -> Option<&str> {
        match self.0.last() {
            Some(Seg::Key(k)) => Some(k),
            _ => None,
        }
    }

    /// The first segment if it is a key (the top level section).
    #[must_use]
    pub fn section(&self) -> Option<&str> {
        match self.0.first() {
            Some(Seg::Key(k)) => Some(k),
            _ => None,
        }
    }

    /// Whether `prefix` is a prefix of (or equal to) this path.
    #[must_use]
    pub fn starts_with(&self, prefix: &Self) -> bool {
        self.0.starts_with(&prefix.0)
    }

    /// Whether one of the paths is a prefix of the other (they refer to overlapping values).
    #[must_use]
    pub fn overlaps(&self, other: &Self) -> bool {
        self.starts_with(other) || other.starts_with(self)
    }

    /// The textual form with every array index written as `[]` (`rgb.devices[].led_count`): the
    /// form in which labels and option sources are registered for every element of a list.
    #[must_use]
    pub fn pattern(&self) -> String {
        let mut out = String::new();
        for seg in &self.0 {
            match seg {
                Seg::Index(_) => out.push_str("[]"),
                Seg::Key(k) => {
                    if !out.is_empty() {
                        out.push('.');
                    }
                    out.push_str(&Self(vec![Seg::Key(k.clone())]).to_string());
                }
            }
        }
        out
    }

    /// Whether the path fits `pattern`: keys as written (`*` stands for any one key, e.g. the
    /// name of a scene) and `[]` for any index, e.g. `wallpaper.scenes.*.layers[].image`.
    #[must_use]
    pub fn fits(&self, pattern: &str) -> bool {
        let mut want: Vec<Option<&str>> = Vec::new();
        for part in pattern.split('.') {
            let mut name = part;
            let mut indices = 0;
            while let Some(rest) = name.strip_suffix("[]") {
                name = rest;
                indices += 1;
            }
            if !name.is_empty() {
                want.push(Some(name));
            }
            want.extend(std::iter::repeat_n(None, indices));
        }
        want.len() == self.0.len()
            && want.iter().zip(&self.0).all(|(w, seg)| match (w, seg) {
                (None, Seg::Index(_)) => true,
                (Some("*"), Seg::Key(_)) => true,
                (Some(name), Seg::Key(k)) => name == k,
                _ => false,
            })
    }

    /// The same path with every array index removed (used to look up schema nodes and labels).
    #[must_use]
    pub fn without_indices(&self) -> Vec<&str> {
        self.0
            .iter()
            .filter_map(|s| match s {
                Seg::Key(k) => Some(k.as_str()),
                Seg::Index(_) => None,
            })
            .collect()
    }
}

fn is_bare(key: &str) -> bool {
    !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

impl fmt::Display for KeyPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, seg) in self.0.iter().enumerate() {
            match seg {
                Seg::Index(n) => write!(f, "[{n}]")?,
                Seg::Key(k) => {
                    if i > 0 {
                        f.write_str(".")?;
                    }
                    if is_bare(k) {
                        f.write_str(k)?;
                    } else {
                        f.write_str("\"")?;
                        for c in k.chars() {
                            if c == '"' || c == '\\' {
                                f.write_str("\\")?;
                            }
                            write!(f, "{c}")?;
                        }
                        f.write_str("\"")?;
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_display_roundtrip() {
        for text in [
            "general.resize_delta",
            "monitors[0].workspaces[2].layout",
            "hotkeys.bindings.\"alt+h\"",
            "hotkeys.modes.resize.bindings.\"shift+h\"",
            "rules",
            "a[1][2].b",
            "bar.widgets.\"my widget\".type",
            "x.\"quote\\\"d\"",
        ] {
            let p = KeyPath::parse(text);
            assert_eq!(p.to_string(), text, "{p:?}");
            assert_eq!(KeyPath::parse(&p.to_string()), p);
        }
    }

    #[test]
    fn parse_segments() {
        let p = KeyPath::parse("monitors[0].workspaces[2].layout");
        assert_eq!(
            p.segments(),
            &[
                Seg::Key("monitors".into()),
                Seg::Index(0),
                Seg::Key("workspaces".into()),
                Seg::Index(2),
                Seg::Key("layout".into())
            ]
        );
        assert_eq!(KeyPath::parse("hotkeys.bindings.\"alt+h\"").last_key(), Some("alt+h"));
        // Unquoted policy keys with special characters still parse.
        assert_eq!(KeyPath::parse("hotkeys.bindings.alt+h").last_key(), Some("alt+h"));
        assert!(KeyPath::parse("").is_root());
        assert_eq!(KeyPath::parse("a[x]").segments(), &[Seg::Key("a".into()), Seg::Key("x".into())]);
    }

    #[test]
    fn prefixes() {
        let p = KeyPath::parse("bar.widgets.clock.format");
        assert!(p.starts_with(&KeyPath::parse("bar")));
        assert!(p.starts_with(&KeyPath::parse("bar.widgets.clock")));
        assert!(!p.starts_with(&KeyPath::parse("bar.widgets.cl")));
        assert!(KeyPath::parse("bar").overlaps(&p));
        assert!(!KeyPath::parse("rgb").overlaps(&p));
        assert_eq!(p.parent().unwrap().to_string(), "bar.widgets.clock");
        assert_eq!(KeyPath::root().parent(), None);
        assert_eq!(KeyPath::parse("rules[3].exe").without_indices(), vec!["rules", "exe"]);
        assert_eq!(KeyPath::from_keys(&["a", "b"]).key("c").index(1).to_string(), "a.b.c[1]");
        assert_eq!(p.section(), Some("bar"));
    }

    #[test]
    fn patterns() {
        let p = KeyPath::parse("rgb.devices[3].led_count");
        assert_eq!(p.pattern(), "rgb.devices[].led_count");
        assert_eq!(KeyPath::parse("a[1][2].\"b c\"").pattern(), "a[][].\"b c\"");
        assert!(p.fits("rgb.devices[].led_count"));
        assert!(!p.fits("rgb.devices.led_count") && !p.fits("rgb.devices[]") && !p.fits("rgb.*[].zone"));
        assert!(p.fits("rgb.*[].led_count"), "* is any key");
        assert!(KeyPath::parse("wallpaper.scenes.lake.layers[0].image").fits("wallpaper.scenes.*.layers[].image"));
        assert!(KeyPath::parse("bar.monitors[1]").fits("bar.monitors[]"));
        assert!(!KeyPath::parse("bar.monitors").fits("bar.monitors[]"));
        assert!(KeyPath::parse("x[0][1]").fits("x[][]") && !KeyPath::parse("x[0]").fits("x[][]"));
    }
}
