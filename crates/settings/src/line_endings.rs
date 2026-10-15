//! Line endings of `tessera.toml`.
//!
//! `toml_edit` writes every line break of the document structure as `\n`, also the ones it read
//! as `\r\n`, and keeps the text of strings exactly. [`restore`] gives the line breaks of the
//! saved text the endings of the original file:
//!
//! * A line that is also in the original keeps its line ending (found at the same place in the
//!   file, or by its text if that is unambiguous).
//! * New and changed lines get the line ending most lines of the original have (on a tie the
//!   ending of the first line).
//! * Line breaks inside multi-line strings are part of the value and are never changed; this
//!   function only touches the line breaks between the tokens of the file.
//!
//! [`crate::patch::render`] converts before it verifies the result, so a conversion that changed a
//! value could never be written.
//!
//! The text editor works with plain line breaks ([`to_lf`]): a text field treats `\r` as a
//! character of its own. Applied text gets the line endings back with [`restore`].

use std::collections::HashMap;

/// How far ahead (in lines) a line of the new text is searched in the original text.
const LOOKAHEAD: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Normal,
    Comment,
    Basic,
    Literal,
    MultiBasic,
    MultiLiteral,
}

/// Byte offsets of the line breaks (`\n`) of a TOML text that are not part of a string value.
fn structural_breaks(text: &str) -> Vec<usize> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut state = State::Normal;
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        match state {
            State::Normal => match c {
                b'#' => state = State::Comment,
                b'"' if b[i..].starts_with(b"\"\"\"") => {
                    state = State::MultiBasic;
                    i += 3;
                    continue;
                }
                b'"' => state = State::Basic,
                b'\'' if b[i..].starts_with(b"'''") => {
                    state = State::MultiLiteral;
                    i += 3;
                    continue;
                }
                b'\'' => state = State::Literal,
                b'\n' => out.push(i),
                _ => {}
            },
            State::Comment | State::Basic | State::Literal if c == b'\n' => {
                // The end of a comment (a line break in a one-line string is invalid TOML;
                // continue as if the string ended).
                out.push(i);
                state = State::Normal;
            }
            State::Comment => {}
            State::Basic => match c {
                b'\\' => i += 1,
                b'"' => state = State::Normal,
                _ => {}
            },
            State::Literal => {
                if c == b'\'' {
                    state = State::Normal;
                }
            }
            State::MultiBasic | State::MultiLiteral => {
                let quote = if state == State::MultiBasic { b'"' } else { b'\'' };
                if c == b'\\' && state == State::MultiBasic {
                    i += 1;
                } else if c == quote && b[i..].starts_with(&[quote; 3]) {
                    // Up to two more quotes directly before the delimiter belong to the string.
                    let mut n = 3;
                    while n < 5 && b.get(i + n) == Some(&quote) {
                        n += 1;
                    }
                    i += n;
                    state = State::Normal;
                    continue;
                }
            }
        }
        i += 1;
    }
    out
}

/// The lines of a text (without their line break) and whether each ended with `\r\n`; the text
/// after the last line break is returned separately.
fn lines(text: &str) -> (Vec<(&str, bool)>, &str) {
    let mut out = Vec::new();
    let mut start = 0;
    for nl in structural_breaks(text) {
        let crlf = nl > start && text.as_bytes()[nl - 1] == b'\r';
        out.push((&text[start..if crlf { nl - 1 } else { nl }], crlf));
        start = nl + 1;
    }
    (out, &text[start..])
}

/// Whether most lines of `text` end with `\r\n` (on a tie: whether the first one does).
#[must_use]
pub fn mostly_crlf(text: &str) -> bool {
    let (lines, _) = lines(text);
    let crlf = lines.iter().filter(|(_, c)| *c).count();
    let lf = lines.len() - crlf;
    crlf > lf || (crlf == lf && lines.first().is_some_and(|(_, c)| *c))
}

/// `text` with plain line breaks (`\n`) between its lines; line breaks inside multi-line strings
/// are part of the value and stay as they are.
#[must_use]
pub fn to_lf(text: &str) -> String {
    let (lines, rest) = lines(text);
    let mut out = String::with_capacity(text.len());
    for (line, _) in lines {
        out.push_str(line);
        out.push('\n');
    }
    out.push_str(rest);
    out
}

/// `text` with the line endings of `original` (see the module documentation).
#[must_use]
pub fn restore(original: &str, text: &str) -> String {
    let (old, _) = lines(original);
    let crlf_default = mostly_crlf(original);
    // Where each line occurs in the original, and which endings it has there.
    let mut positions: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut endings: HashMap<&str, (bool, bool)> = HashMap::new();
    for (i, (line, crlf)) in old.iter().enumerate() {
        positions.entry(line).or_default().push(i);
        let e = endings.entry(line).or_default();
        if *crlf {
            e.0 = true;
        } else {
            e.1 = true;
        }
    }
    let (new, rest) = lines(text);
    let mut out = String::with_capacity(text.len() + new.len());
    let mut cursor = 0;
    for (line, _) in new {
        // The same line at (or shortly after) the current place of the original.
        let here = positions
            .get(line)
            .and_then(|p| p.iter().copied().find(|&i| i >= cursor))
            .filter(|&i| i - cursor <= LOOKAHEAD);
        let crlf = match here {
            Some(i) => {
                cursor = i + 1;
                old[i].1
            }
            None => match endings.get(line) {
                Some((true, false)) => true,
                Some((false, true)) => false,
                _ => crlf_default,
            },
        };
        out.push_str(line);
        out.push_str(if crlf { "\r\n" } else { "\n" });
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lf(text: &str) -> String {
        text.replace("\r\n", "\n")
    }

    #[test]
    fn breaks_inside_strings_are_not_structural() {
        let text = "a = \"\"\"x\ny\"\"\" # c\nb = '''p\nq'''\nc = \"#\" # \"\"\"\nd = 1\n";
        let breaks: Vec<usize> = structural_breaks(text);
        let lines: Vec<&str> = {
            let mut start = 0;
            breaks
                .iter()
                .map(|&nl| {
                    let l = &text[start..nl];
                    start = nl + 1;
                    l
                })
                .collect()
        };
        assert_eq!(lines, ["a = \"\"\"x\ny\"\"\" # c", "b = '''p\nq'''", "c = \"#\" # \"\"\"", "d = 1"]);
        // Quotes before the closing delimiter and escapes.
        let text = "a = \"\"\"x\"\"\"\"\nb = \"\"\"\\\"\"\"\"\nc = \"\\\"\" # x\n";
        assert!(toml::from_str::<toml::Table>(text).is_ok(), "{text}");
        assert_eq!(structural_breaks(text).len(), 3, "{text}");
    }

    #[test]
    fn unchanged_text_keeps_mixed_endings() {
        for original in [
            "# header\r\n[general]\nresize_delta = 5\n\n[layout]\r\ndefault = \"bsp\"\r\n",
            "a = 1\r\nb = 2\r\n",
            "a = 1\nb = 2",
            "",
            "\r\n\n\r\n\n",
        ] {
            assert_eq!(restore(original, &lf(original)), original, "{original:?}");
        }
    }

    #[test]
    fn new_lines_get_the_majority_ending() {
        let original = "# pasted\r\n[general]\nresize_delta = 5\nx = 1\n";
        let edited = "# pasted\n[general]\nresize_delta = 6\nx = 1\nnew = true\n";
        assert_eq!(restore(original, edited), "# pasted\r\n[general]\nresize_delta = 6\nx = 1\nnew = true\n");
        let original = "[general]\r\nresize_delta = 5\r\n# lf\n";
        assert_eq!(
            restore(original, "[general]\nresize_delta = 5\nnew = 1\n# lf\n"),
            "[general]\r\nresize_delta = 5\r\nnew = 1\r\n# lf\n"
        );
        // A tie is decided by the first line.
        assert!(mostly_crlf("a = 1\r\nb = 2\n"));
        assert!(!mostly_crlf("a = 1\nb = 2\r\n"));
        assert!(!mostly_crlf(""));
    }

    #[test]
    fn line_breaks_in_strings_are_kept() {
        // A multi-line string with LF inside a CRLF file is a value: it stays LF.
        let original = "a = 1\r\ns = \"\"\"x\ny\"\"\"\r\n";
        let edited = "a = 2\ns = \"\"\"x\ny\"\"\"\n";
        assert_eq!(restore(original, edited), "a = 2\r\ns = \"\"\"x\ny\"\"\"\r\n");
        let back: toml::Table = toml::from_str(&restore(original, edited)).unwrap();
        assert_eq!(back["s"].as_str(), Some("x\ny"));
    }

    #[test]
    fn plain_line_breaks_for_the_text_editor() {
        let original = "# header\r\n[general]\nresize_delta = 5\r\ns = \"\"\"x\r\ny\"\"\"\r\nlast = 1";
        let plain = to_lf(original);
        assert_eq!(plain, "# header\n[general]\nresize_delta = 5\ns = \"\"\"x\r\ny\"\"\"\nlast = 1");
        assert_eq!(restore(original, &plain), original, "the round trip keeps every ending");
        let back: toml::Table = toml::from_str(&plain).unwrap();
        assert_eq!(back["general"]["s"].as_str(), Some("x\r\ny"), "line breaks inside strings are values");
        // A line typed into a CRLF file gets CRLF.
        let crlf = "[general]\r\nresize_delta = 5\r\n";
        let typed = format!("{}focus_follows_mouse = true\n", to_lf(crlf));
        assert_eq!(restore(crlf, &typed), "[general]\r\nresize_delta = 5\r\nfocus_follows_mouse = true\r\n");
    }

    #[test]
    fn moved_lines_keep_their_endings() {
        let original = "[[rules]]\r\nexe = \"a\"\r\n\r\n[[rules]]\nexe = \"b\"\n";
        let moved = "[[rules]]\nexe = \"b\"\n\n[[rules]]\nexe = \"a\"\n";
        let out = restore(original, moved);
        assert!(out.contains("exe = \"b\"\n") && out.contains("exe = \"a\"\r\n"), "{out:?}");
    }
}
