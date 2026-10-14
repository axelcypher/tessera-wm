//! Unicode helpers: grapheme-ish clusters, truncation with an ellipsis and sanitising of
//! untrusted text (custom command output, window titles).
//!
//! The cluster segmentation is an approximation of Unicode extended grapheme clusters that is
//! good enough for a status bar: combining marks, variation selectors, emoji modifiers, tag
//! characters and zero-width-joiner sequences stay attached to their base character and
//! regional indicators are paired into flags. Truncation therefore never splits UTF-8 and
//! practically never splits a user-perceived character.

use std::borrow::Cow;

/// The character appended by [`truncate`].
pub const ELLIPSIS: char = '\u{2026}';

const ZWJ: char = '\u{200D}';

/// Characters that extend the preceding cluster.
fn is_extender(c: char) -> bool {
    matches!(
        u32::from(c),
        0x0300..=0x036F         // combining diacritical marks
            | 0x0483..=0x0489   // Cyrillic combining marks
            | 0x0591..=0x05BD   // Hebrew points
            | 0x05BF | 0x05C1 | 0x05C2 | 0x05C4 | 0x05C5 | 0x05C7
            | 0x0610..=0x061A   // Arabic marks
            | 0x064B..=0x065F
            | 0x0670
            | 0x06D6..=0x06DC
            | 0x06DF..=0x06E4
            | 0x06E7 | 0x06E8
            | 0x06EA..=0x06ED
            | 0x0900..=0x0903   // Devanagari signs
            | 0x093A..=0x093C
            | 0x093E..=0x094F
            | 0x0951..=0x0957
            | 0x0962 | 0x0963
            | 0x0E31 | 0x0E34..=0x0E3A | 0x0E47..=0x0E4E // Thai vowels and tone marks
            | 0x1AB0..=0x1AFF   // combining diacritical marks extended
            | 0x1DC0..=0x1DFF   // combining diacritical marks supplement
            | 0x200C | 0x200D   // ZWNJ, ZWJ
            | 0x20D0..=0x20FF   // combining marks for symbols
            | 0x3099 | 0x309A   // kana voiced sound marks
            | 0xFE00..=0xFE0F   // variation selectors
            | 0xFE20..=0xFE2F   // combining half marks
            | 0x1F3FB..=0x1F3FF // emoji skin tone modifiers
            | 0xE0020..=0xE007F // tag characters (subdivision flags)
            | 0xE0100..=0xE01EF // variation selectors supplement
    )
}

fn is_regional_indicator(c: char) -> bool {
    matches!(u32::from(c), 0x1F1E6..=0x1F1FF)
}

/// Iterator over the grapheme-ish clusters of a string, see [`clusters`].
#[derive(Debug, Clone)]
pub struct Clusters<'a> {
    rest: &'a str,
}

impl<'a> Iterator for Clusters<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<&'a str> {
        let mut chars = self.rest.char_indices();
        let (_, first) = chars.next()?;
        let mut end = first.len_utf8();
        let mut prev = first;
        let mut regional = usize::from(is_regional_indicator(first));
        for (i, c) in chars {
            let joins = is_extender(c) || prev == ZWJ || (is_regional_indicator(c) && regional == 1);
            if !joins {
                break;
            }
            if is_regional_indicator(c) {
                regional += 1;
            }
            end = i + c.len_utf8();
            prev = c;
        }
        let (cluster, rest) = self.rest.split_at(end);
        self.rest = rest;
        Some(cluster)
    }
}

/// Splits `s` into grapheme-ish clusters (user perceived characters).
#[must_use]
pub fn clusters(s: &str) -> Clusters<'_> {
    Clusters { rest: s }
}

/// Number of grapheme-ish clusters in `s`.
#[must_use]
pub fn cluster_count(s: &str) -> usize {
    clusters(s).count()
}

/// Byte offset after the first `n` clusters of `s` (or `s.len()` if it has fewer).
#[must_use]
pub fn cluster_boundary(s: &str, n: usize) -> usize {
    clusters(s).take(n).map(str::len).sum()
}

/// Truncates `s` to at most `max` clusters. If it is longer, the first `max - 1` clusters are
/// kept (without trailing whitespace) and an ellipsis is appended, so the result never exceeds
/// `max` clusters. `max == 0` yields an empty string.
#[must_use]
pub fn truncate(s: &str, max: usize) -> Cow<'_, str> {
    if max == 0 {
        return Cow::Borrowed("");
    }
    // Avoid counting the whole string: only look one cluster past the limit.
    if clusters(s).nth(max).is_none() {
        return Cow::Borrowed(s);
    }
    let cut = cluster_boundary(s, max - 1);
    let mut out = s[..cut].trim_end().to_owned();
    out.push(ELLIPSIS);
    Cow::Owned(out)
}

/// Characters that are removed from untrusted single-line text: control characters (C0, DEL,
/// C1) and bidirectional overrides/isolates, which could reorder the rest of the bar's text.
fn is_unsafe(c: char) -> bool {
    c.is_control() || matches!(u32::from(c), 0x202A..=0x202E | 0x2066..=0x2069 | 0x061C | 0x200E | 0x200F)
}

/// Removes ANSI escape sequences (CSI `ESC [ … final`, OSC `ESC ] … BEL|ESC \` and two-byte
/// `ESC x` sequences).
#[must_use]
pub fn strip_ansi(s: &str) -> Cow<'_, str> {
    if !s.contains('\u{1b}') {
        return Cow::Borrowed(s);
    }
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum State {
        Text,
        Escape,
        Csi,
        Osc,
        OscEscape,
    }
    let mut out = String::with_capacity(s.len());
    let mut state = State::Text;
    for c in s.chars() {
        state = match (state, c) {
            (State::Text, '\u{1b}') => State::Escape,
            (State::Text, c) => {
                out.push(c);
                State::Text
            }
            (State::Escape, '[') => State::Csi,
            (State::Escape, ']') => State::Osc,
            // Any other character completes a two-character escape sequence.
            (State::Escape, _) => State::Text,
            (State::Csi, c) if ('\u{40}'..='\u{7e}').contains(&c) => State::Text,
            (State::Csi, _) => State::Csi,
            (State::Osc, '\u{07}') => State::Text,
            (State::Osc, '\u{1b}') => State::OscEscape,
            (State::Osc, _) => State::Osc,
            (State::OscEscape, '\\') => State::Text,
            (State::OscEscape, _) => State::Osc,
        };
    }
    Cow::Owned(out)
}

/// Makes untrusted text safe to show on a single line: escape sequences and control/bidi
/// characters are removed, tabs become spaces, runs of whitespace are collapsed, the result is
/// trimmed and limited to `max_clusters` clusters (with an ellipsis).
#[must_use]
pub fn sanitize_line(s: &str, max_clusters: usize) -> String {
    let stripped = strip_ansi(s);
    let mut out = String::with_capacity(stripped.len().min(max_clusters.saturating_mul(4)));
    let mut pending_space = false;
    for c in stripped.chars() {
        if c.is_whitespace() {
            pending_space = !out.is_empty();
            continue;
        }
        if is_unsafe(c) {
            continue;
        }
        if pending_space {
            out.push(' ');
            pending_space = false;
        }
        out.push(c);
    }
    truncate(&out, max_clusters).into_owned()
}

/// Extracts the text shown by a `custom` widget from the decoded output of its command: the
/// first line that is not blank (a leading byte order mark is ignored), sanitised with
/// [`sanitize_line`] and capped at `max_clusters` clusters.
#[must_use]
pub fn command_output_text(text: &str, max_clusters: usize) -> String {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    text.lines().map(|line| sanitize_line(line, max_clusters)).find(|line| !line.is_empty()).unwrap_or_default()
}

/// [`command_output_text`] for raw output decoded as UTF-8 (invalid sequences replaced).
#[must_use]
pub fn command_output_line(raw: &[u8], max_clusters: usize) -> String {
    command_output_text(&String::from_utf8_lossy(raw), max_clusters)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clusters_keep_combining_marks_and_emoji_sequences() {
        assert_eq!(clusters("abc").collect::<Vec<_>>(), ["a", "b", "c"]);
        // e + combining acute accent.
        assert_eq!(clusters("e\u{301}x").collect::<Vec<_>>(), ["e\u{301}", "x"]);
        // Family emoji: man ZWJ woman ZWJ girl.
        let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
        assert_eq!(cluster_count(family), 1);
        // Thumbs up with skin tone modifier and a variation selector heart.
        assert_eq!(cluster_count("\u{1F44D}\u{1F3FD}\u{2764}\u{FE0F}"), 2);
        // Two flags (DE, FR) are two clusters of two regional indicators each.
        let flags = "\u{1F1E9}\u{1F1EA}\u{1F1EB}\u{1F1F7}";
        assert_eq!(clusters(flags).collect::<Vec<_>>(), ["\u{1F1E9}\u{1F1EA}", "\u{1F1EB}\u{1F1F7}"]);
        assert_eq!(cluster_count(""), 0);
    }

    #[test]
    fn truncate_counts_clusters_not_bytes() {
        assert_eq!(truncate("hello", 5), "hello");
        assert_eq!(truncate("hello", 10), "hello");
        assert_eq!(truncate("hello world", 6), "hello\u{2026}");
        assert_eq!(truncate("héllo wörld", 4), "hél\u{2026}");
        assert_eq!(truncate("日本語のタイトル", 3), "日本\u{2026}");
        assert_eq!(truncate("abc", 1), "\u{2026}");
        assert_eq!(truncate("abc", 0), "");
        assert_eq!(truncate("", 0), "");
        // Never splits a combining sequence.
        assert_eq!(truncate("e\u{301}e\u{301}e\u{301}", 2), "e\u{301}\u{2026}");
        let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
        let s = format!("{family}{family}{family}");
        assert_eq!(truncate(&s, 2), format!("{family}\u{2026}"));
        // Borrowed when nothing changes.
        assert!(matches!(truncate("abc", 3), Cow::Borrowed(_)));
    }

    #[test]
    fn truncate_result_is_always_valid_and_bounded() {
        let samples = ["", "a", "ab c", "e\u{301}\u{302}x", "\u{1F1E9}\u{1F1EA}\u{1F1EB}", "日本語", "a\u{200D}b"];
        for s in samples {
            for max in 0..6 {
                let t = truncate(s, max);
                assert!(cluster_count(&t) <= max, "{s:?} {max} -> {t:?}");
            }
        }
    }

    #[test]
    fn random_text_is_truncated_and_sanitised_safely() {
        // Building blocks that stress the cluster rules: combining marks, ZWJ sequences,
        // regional indicators, skin tones, CJK, controls, bidi overrides and escapes.
        const PIECES: [&str; 16] = [
            "a",
            " ",
            "e\u{301}",
            "\u{200D}",
            "\u{1F468}",
            "\u{1F1E9}",
            "\u{1F3FD}",
            "\u{FE0F}",
            "日",
            "\t",
            "\u{7}",
            "\u{202E}",
            "\u{1b}[31m",
            "\u{1b}]0;x\u{7}",
            "\r\n",
            "\u{E0067}",
        ];
        let mut seed = 0x1234_5678_u64;
        let mut next = || {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) as usize
        };
        for _ in 0..2_000 {
            let len = next() % 24;
            let s: String = (0..len).map(|_| PIECES[next() % PIECES.len()]).collect();
            let max = next() % 10;
            let t = truncate(&s, max);
            assert!(cluster_count(&t) <= max, "{s:?} {max} -> {t:?}");
            if t != s {
                let kept = t.strip_suffix(ELLIPSIS).unwrap_or(&t);
                assert!(s.starts_with(kept), "the kept part is a prefix: {s:?} -> {t:?}");
            }
            let line = sanitize_line(&s, 16);
            assert!(cluster_count(&line) <= 16, "{s:?} -> {line:?}");
            assert!(!line.chars().any(|c| c.is_control() || is_unsafe(c)), "{s:?} -> {line:?}");
            assert_eq!(line, line.trim(), "trimmed: {s:?}");
            assert!(!line.contains("  "), "whitespace collapsed: {s:?} -> {line:?}");
        }
    }

    #[test]
    fn ansi_sequences_are_removed() {
        assert_eq!(strip_ansi("\u{1b}[31mred\u{1b}[0m"), "red");
        assert_eq!(strip_ansi("a\u{1b}]0;title\u{7}b"), "ab");
        assert_eq!(strip_ansi("a\u{1b}]8;;http://x\u{1b}\\link"), "alink");
        assert_eq!(strip_ansi("x\u{1b}(By"), "xBy");
        assert_eq!(strip_ansi("plain"), "plain");
        // An unterminated sequence swallows the rest instead of leaking escape bytes.
        assert_eq!(strip_ansi("ok\u{1b}[12"), "ok");
    }

    #[test]
    fn sanitize_removes_controls_and_collapses_whitespace() {
        assert_eq!(sanitize_line("  a\tb  \u{7}c\u{0}  ", 100), "a b c");
        assert_eq!(sanitize_line("\u{202E}evil", 100), "evil");
        assert_eq!(sanitize_line("abcdef", 4), "abc\u{2026}");
        assert_eq!(sanitize_line("", 4), "");
        assert_eq!(sanitize_line("\u{85}x", 4), "x");
    }

    #[test]
    fn command_output_takes_the_first_non_blank_line() {
        assert_eq!(command_output_line(b"\xef\xbb\xbf  +21\xc2\xb0C \r\nsecond\r\n", 64), "+21°C");
        assert_eq!(command_output_line(b"\r\n   \nvalue\n", 64), "value");
        assert_eq!(command_output_line(b"", 64), "");
        assert_eq!(command_output_line(b"\xff\xfeok", 64), "\u{FFFD}\u{FFFD}ok");
        assert_eq!(command_output_line(b"\x1b[1;32mgreen\x1b[0m", 64), "green");
        let long = "x".repeat(1000);
        assert_eq!(cluster_count(&command_output_line(long.as_bytes(), 64)), 64);
        assert_eq!(command_output_text("\u{feff}\n\t ok \u{1b}[0m\nmore", 64), "ok");
        assert_eq!(command_output_text("a\rb", 64), "a b", "a lone CR is whitespace, never a line break");
        assert_eq!(command_output_text("\u{0}\u{1}\n\u{7f}", 64), "", "control-only lines are blank");
    }
}
