//! Validation findings and their lookup by configuration path.

use std::fmt;

use crate::keypath::KeyPath;

/// Severity of a finding. Errors block saving, warnings do not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Severity {
    /// The configuration works, but probably not as intended.
    Warning,
    /// The daemon would refuse the configuration.
    Error,
}

/// One finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// How serious it is.
    pub severity: Severity,
    /// The offending value (the root for findings about the whole file).
    pub path: KeyPath,
    /// What is wrong.
    pub message: String,
}

impl Problem {
    /// A new finding.
    #[must_use]
    pub fn new(severity: Severity, path: KeyPath, message: impl Into<String>) -> Self {
        Self { severity, path, message: message.into() }
    }

    /// An error.
    #[must_use]
    pub fn error(path: KeyPath, message: impl Into<String>) -> Self {
        Self::new(Severity::Error, path, message)
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let level = match self.severity {
            Severity::Warning => "warning",
            Severity::Error => "error",
        };
        if self.path.is_root() {
            write!(f, "{level}: {}", self.message)
        } else {
            write!(f, "{level}: {}: {}", self.path, self.message)
        }
    }
}

/// All findings of the current values.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Problems {
    items: Vec<Problem>,
}

impl Problems {
    /// Collects findings, dropping exact duplicates and sorting errors first.
    #[must_use]
    pub fn new(mut items: Vec<Problem>) -> Self {
        items.sort_by(|a, b| {
            b.severity.cmp(&a.severity).then_with(|| a.path.cmp(&b.path)).then_with(|| a.message.cmp(&b.message))
        });
        items.dedup();
        Self { items }
    }

    /// All findings.
    #[must_use]
    pub fn all(&self) -> &[Problem] {
        &self.items
    }

    /// Whether there are no findings.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Whether at least one error exists (saving is blocked).
    #[must_use]
    pub fn has_errors(&self) -> bool {
        self.items.iter().any(|p| p.severity == Severity::Error)
    }

    /// Number of errors and warnings.
    #[must_use]
    pub fn counts(&self) -> (usize, usize) {
        let errors = self.items.iter().filter(|p| p.severity == Severity::Error).count();
        (errors, self.items.len() - errors)
    }

    /// Findings for exactly this value.
    pub fn at<'a>(&'a self, path: &'a KeyPath) -> impl Iterator<Item = &'a Problem> + 'a {
        self.items.iter().filter(move |p| p.path == *path)
    }

    /// Findings for this value or anything inside it.
    pub fn under<'a>(&'a self, path: &'a KeyPath) -> impl Iterator<Item = &'a Problem> + 'a {
        self.items.iter().filter(move |p| p.path.starts_with(path))
    }

    /// The worst severity at or below `path`.
    #[must_use]
    pub fn worst_under(&self, path: &KeyPath) -> Option<Severity> {
        self.under(path).map(|p| p.severity).max()
    }

    /// Findings whose top level section is one of `sections` (`""` matches whole-file findings).
    pub fn in_sections<'a>(&'a self, sections: &'a [&'a str]) -> impl Iterator<Item = &'a Problem> + 'a {
        self.items.iter().filter(move |p| sections.contains(&p.path.section().unwrap_or("")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup_by_path() {
        let p = Problems::new(vec![
            Problem::new(Severity::Warning, KeyPath::parse("rules[0].workspace"), "w"),
            Problem::error(KeyPath::parse("rules[1].exe"), "e"),
            Problem::error(KeyPath::parse("rules[1].exe"), "e"),
            Problem::error(KeyPath::root(), "file"),
        ]);
        assert_eq!(p.all().len(), 3, "duplicates are dropped");
        assert_eq!(p.all()[0].severity, Severity::Error, "errors first");
        assert!(p.has_errors());
        assert_eq!(p.counts(), (2, 1));
        assert_eq!(p.at(&KeyPath::parse("rules[1].exe")).count(), 1);
        assert_eq!(p.under(&KeyPath::parse("rules")).count(), 2);
        assert_eq!(p.worst_under(&KeyPath::parse("rules[0]")), Some(Severity::Warning));
        assert_eq!(p.worst_under(&KeyPath::parse("bar")), None);
        assert_eq!(p.in_sections(&["rules"]).count(), 2);
        assert_eq!(p.in_sections(&[""]).count(), 1);
        assert_eq!(p.all()[0].to_string(), "error: file");
    }
}
