//! The neutral wording of the migration report: the settings application shows what was imported
//! without naming the programs the files come from (the client's decision of 14.11.2026), while
//! `tesserac migrate` keeps naming them.
//!
//! Every entry is named after the kind of settings it is about ([`source_label`]) and its message
//! is reworded by [`neutral_text`]: known phrases first, so that the sentences still read well,
//! then any remaining mention of the programs.

use std::sync::LazyLock;

use regex::Regex;

use super::{MigrationInput, MigrationReport};

/// How the report and the generated comments name the files and programs the settings come
/// from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Wording {
    /// Name the programs and their files (`tesserac migrate`).
    #[default]
    Named,
    /// Describe the settings by what they are, without naming other programs (the settings
    /// application).
    Neutral,
}

/// The kind of settings a report source (a file name) stands for, as the settings application
/// shows it.
#[must_use]
pub fn source_label(source: &str) -> &'static str {
    match source {
        "komorebi.json" => "Window settings",
        "applications.json" => "App rules",
        "whkdrc" | "komorebi.ahk" => "Hotkeys",
        "komorebi.bar.json" | "yasb config.yaml" => "Bar",
        "yasb styles.css" => "Bar styles",
        _ => "Settings",
    }
}

/// Where the imported settings come from, for the comment at the top of the generated file:
/// "Migrated from komorebi and yasb" (named) or "Imported" (neutral). The caller adds who
/// converted them ("by `tesserac migrate`").
#[must_use]
pub fn origin_phrase(input: &MigrationInput, wording: Wording) -> &'static str {
    if wording == Wording::Neutral {
        return "Imported";
    }
    match (input.yasb_config.is_some(), input.komorebi_json.is_some() || input.whkdrc.is_some()) {
        (true, true) => "Migrated from komorebi and yasb",
        (true, false) => "Migrated from yasb",
        (false, _) => "Migrated from komorebi",
    }
}

/// Phrases of the report messages and their neutral wording, longest and most specific first.
const PHRASES: &[(&str, &str)] = &[
    (
        "a yasb configuration was given as well; only the yasb bar was migrated",
        "two bar configurations were given; only the one in YAML was imported",
    ),
    (
        "styles.css is only migrated together with yasb's config.yaml",
        "the bar styles are only imported together with the bar settings they belong to",
    ),
    (
        "both whkdrc and komorebi.ahk were given; only whkdrc was migrated",
        "a hotkey file and a hotkey script were given; only the hotkey file was imported",
    ),
    (
        "komorebi start/stop/reload commands are not needed",
        "start/stop/reload commands of the window manager are not needed",
    ),
    ("options that komorebi.json does not set", "options that the window settings do not set"),
    ("komorebi.json reserves space", "the window settings reserve space"),
    ("a deprecated komorebi option", "a deprecated option"),
    ("komorebi-bar positions", "the old bar's positions"),
    ("does not call komorebic", "does not call the window manager"),
    ("komorebi.bar.json", "the bar settings"),
    ("komorebi.json", "the window settings"),
    ("komorebi.ahk", "the hotkey script"),
    ("yasb's config.yaml", "the bar settings"),
    ("yasb config.yaml", "the bar settings"),
    ("yasb styles.css", "the bar styles"),
    ("whkdrc", "the hotkey file"),
    ("komorebi-bar", "the old bar"),
    ("komorebic", "the window manager's command line"),
    ("komorebi's", "the window manager's"),
    ("whkd's", "the hotkey program's"),
    ("yasb's", "the old bar's"),
    ("Migrated", "Imported"),
    ("migrated", "imported"),
    ("the migration cannot tell", "the import cannot tell"),
];

/// A name used as the prefix of an identifier (`yasb.clock.ClockWidget`, `.komorebi-workspaces`,
/// `Komorebi.workspaces`): the prefix is dropped.
static PREFIXED: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"(?i)\b(komorebi|yasb|whkd)[._-]").ok());

/// Any other mention of the programs, with its neutral wording.
static WORDS: LazyLock<Vec<(Regex, &'static str)>> = LazyLock::new(|| {
    [
        (r"(?i)komorebic(\.exe)?", "the window manager's command line"),
        (r"(?i)komorebi", "the window manager"),
        (r"(?i)whkd(\.exe)?", "the hotkey program"),
        (r"(?i)yasb", "the old bar"),
    ]
    .into_iter()
    .filter_map(|(pattern, word)| Regex::new(pattern).ok().map(|re| (re, word)))
    .collect()
});

/// `text` without the names of komorebi, whkd and yasb (a message of the report, a problem
/// found in the converted settings).
#[must_use]
pub fn neutral_text(text: &str) -> String {
    let mut out = text.to_owned();
    for (phrase, neutral) in PHRASES {
        if out.contains(phrase) {
            out = out.replace(phrase, neutral);
        }
    }
    if let Some(re) = PREFIXED.as_ref() {
        out = re.replace_all(&out, "").into_owned();
    }
    for (re, word) in WORDS.iter() {
        out = re.replace_all(&out, *word).into_owned();
    }
    out
}

/// The report in the neutral wording.
pub(super) fn reword(mut report: MigrationReport) -> MigrationReport {
    for entry in &mut report.entries {
        entry.source = source_label(entry.source);
        entry.message = neutral_text(&entry.message);
    }
    report.wording = Wording::Neutral;
    report
}
