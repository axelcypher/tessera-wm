//! The texts of the settings app (labels, hints, messages) contain no blocks of spaces: a string
//! literal that is continued on the next line without `\` keeps the line break and the
//! indentation of the source, and a lost `\` leaves a run of spaces in the middle of a sentence
//! (P6v9-N8).

#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// What an escape sequence becomes in [`literals`].
const ESCAPE: char = '\u{1}';

/// The ordinary string literals of `src` (not raw strings, not comments) with their line, as
/// the program sees them, except that every escape (`\n`, `\"`) is [`ESCAPE`]: only line breaks
/// of the source are line breaks, and a `\` at the end of a line drops the line break and the
/// indentation after it.
fn literals(src: &str) -> Vec<(usize, String)> {
    let chars: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let (mut i, mut line) = (0, 1);
    let ident = |c: char| c.is_alphanumeric() || c == '_';
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        match c {
            '\n' => line += 1,
            '/' if next == Some('/') => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
                continue;
            }
            '/' if next == Some('*') => {
                while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                    line += usize::from(chars[i] == '\n');
                    i += 1;
                }
                i += 2;
                continue;
            }
            'r' if (i == 0 || !ident(chars[i - 1])) && matches!(next, Some('"' | '#')) => {
                // A raw string: skip it.
                let mut j = i + 1;
                let mut hashes = 0;
                while chars.get(j) == Some(&'#') {
                    hashes += 1;
                    j += 1;
                }
                if chars.get(j) == Some(&'"') {
                    j += 1;
                    while j < chars.len() && !(chars[j] == '"' && (1..=hashes).all(|k| chars.get(j + k) == Some(&'#')))
                    {
                        line += usize::from(chars[j] == '\n');
                        j += 1;
                    }
                    i = j + 1 + hashes;
                    continue;
                }
            }
            '\'' => {
                // A character literal (`'"'`, `'\''`) or a lifetime.
                if next == Some('\\') {
                    i += 4;
                    continue;
                }
                if chars.get(i + 2) == Some(&'\'') {
                    i += 3;
                    continue;
                }
            }
            '"' => {
                let start = line;
                let mut text = String::new();
                let mut j = i + 1;
                while j < chars.len() && chars[j] != '"' {
                    if chars[j] == '\\' {
                        if chars.get(j + 1) == Some(&'\n') {
                            j += 2;
                            line += 1;
                            while j < chars.len() && chars[j].is_whitespace() {
                                line += usize::from(chars[j] == '\n');
                                j += 1;
                            }
                            continue;
                        }
                        // An escape (`\n`, `\"`): written on purpose, not a word.
                        text.push(ESCAPE);
                        j += 2;
                        continue;
                    }
                    line += usize::from(chars[j] == '\n');
                    text.push(chars[j]);
                    j += 1;
                }
                out.push((start, text));
                i = j + 1;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    out
}

/// A run of `n` or more spaces between words.
fn spaces_between_words(text: &str, n: usize) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == ' ' {
            let start = i;
            while i < chars.len() && chars[i] == ' ' {
                i += 1;
            }
            let before = start.checked_sub(1).and_then(|k| chars.get(k)).copied();
            let after = chars.get(i).copied();
            if i - start >= n
                && before.is_some_and(|c| c.is_alphabetic() || ",.;:".contains(c))
                && after.is_some_and(char::is_alphabetic)
            {
                return true;
            }
            continue;
        }
        i += 1;
    }
    false
}

#[test]
fn texts_have_no_blocks_of_spaces() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&dir, &mut files);
    assert!(files.len() > 20, "{files:?}");
    let mut found = Vec::new();
    for file in &files {
        let src = std::fs::read_to_string(file).unwrap();
        for (line, text) in literals(&src) {
            let broken = text.contains('\n') && text.split('\n').skip(1).any(|l| l.starts_with("  "));
            if broken || spaces_between_words(&text, 4) {
                found.push(format!("{}:{line}: {text:?}", file.display()));
            }
        }
    }
    assert!(found.is_empty(), "texts with blocks of spaces:\n{}", found.join("\n"));
}

#[test]
fn the_scanner_finds_both_traps() {
    let src = "let a = \"one two\";\nlet b = \"part of the product                name\";\n\
               let c = \"first\n        second\";\nlet d = r#\"raw    text  \"#; // \"a    b\"\n";
    let lits = literals(src);
    assert_eq!(lits.len(), 3, "{lits:?}");
    assert!(!spaces_between_words(&lits[0].1, 4));
    assert!(spaces_between_words(&lits[1].1, 4) && lits[1].0 == 2);
    assert!(lits[2].1.contains("\n        second"));
    let continued = "let e = \"a long \\\n         sentence\";\n";
    assert_eq!(literals(continued), [(1, "a long sentence".to_owned())]);
}
