//! Synchronized lyrics in the LRC format: parsing, word timing and what is shown at a playback
//! position.
//!
//! Supported: line time stamps `[mm:ss]`, `[mm:ss.xx]`, `[mm:ss.xxx]` and `[mm:ss:xx]` (several
//! per line repeat it), the `[offset:±ms]` tag (positive values make the lyrics come earlier, as
//! the format defines) and enhanced LRC with word time stamps `<mm:ss.xx>` inside a line; a
//! stamp after the last word ends it. Other tags (`[ar:…]`, `[ti:…]`, …) are ignored.
//!
//! Lines without word stamps get estimated word times: the words of a line are sung one after
//! the other, each taking a share of the line that grows with its number of syllables (vowel
//! groups; a CJK character counts as one syllable and as a word of its own). The line is sung
//! within [`SYLLABLE_MS`] per syllable, but in no more than 90 % of the time until the next line
//! and in no less than [`MIN_SUNG_MS`].
//!
//! [`show`] decides what is visible at a position: the words of the current line that have been
//! sung, or a music break (`♪`) before the first line, on empty lines and when the next line is
//! far away ([`LINGER_MS`] after the current one was sung).

/// Estimated singing time of one syllable.
pub const SYLLABLE_MS: u64 = 280;
/// The shortest time an estimated line is sung in.
pub const MIN_SUNG_MS: u64 = 600;
/// How long the last line counts as sung when no next line follows.
pub const LAST_LINE_MS: u64 = 6_000;
/// How long a line stays after it was sung before a music break is shown (only when the next
/// line is at least [`BREAK_MIN_MS`] away).
pub const LINGER_MS: u64 = 3_000;
/// The shortest gap shown as a music break.
pub const BREAK_MIN_MS: u64 = 1_000;
/// How long before the next line the last word of a line counts as over at the latest
/// ([`Line::over_ms`]).
pub const OVER_LEAD_MS: u64 = 250;
/// The longest LRC text accepted (LRCLIB's longest lyrics are a few tens of kilobytes).
pub const MAX_LRC_BYTES: usize = 512 * 1024;
/// The latest time stamp accepted, in minutes (a week; later ones are broken files).
pub const MAX_MINUTES: u64 = 7 * 24 * 60;

/// One word (or, in enhanced LRC, one timed segment) of a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word {
    /// When it is sung, in milliseconds from the start of the track.
    pub start_ms: u64,
    /// The text with the whitespace that follows it (none between CJK characters).
    pub text: String,
}

/// One line of the lyrics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// When the line starts, in milliseconds.
    pub start_ms: u64,
    /// When its last word is over (the end stamp of enhanced LRC, otherwise estimated).
    pub end_ms: u64,
    /// The words; empty for an empty line (a music break).
    pub words: Vec<Word>,
}

impl Line {
    /// The whole line.
    #[must_use]
    pub fn text(&self) -> String {
        self.words.iter().map(|w| w.text.as_str()).collect::<String>().trim().to_owned()
    }

    /// The first `n` words.
    #[must_use]
    pub fn sung(&self, n: usize) -> String {
        self.words.iter().take(n).map(|w| w.text.as_str()).collect::<String>().trim().to_owned()
    }

    /// Whether the line has no text (a music break).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// When its last word counts as over ([`crate::LyricsInfo::over`]), with the next line
    /// starting at `next_start`: at its end, but while the line is still shown and long enough to
    /// be noticed. A line that ends less than [`OVER_LEAD_MS`] before the next one, or only where
    /// it starts (an end stamp on the next line's start, which enhanced LRC often has, or no end
    /// stamp and a short gap), is over [`OVER_LEAD_MS`] before the next line, yet not before half
    /// of its last word's time (P9v11-N1, P9v12-N1). `None` for an empty line and when the next
    /// line starts with the last word.
    #[must_use]
    pub fn over_ms(&self, next_start: Option<u64>) -> Option<u64> {
        let last = self.words.last()?.start_ms;
        let Some(next) = next_start else { return Some(self.end_ms) };
        (next > last).then(|| self.end_ms.min(next.saturating_sub(OVER_LEAD_MS).max(last + (next - last) / 2)))
    }
}

/// Parsed lyrics, ordered by time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lyrics {
    /// The lines in time order.
    pub lines: Vec<Line>,
    /// Whether the word times come from the file (enhanced LRC) rather than an estimate (true
    /// only if every line with text has word stamps).
    pub word_timed: bool,
}

/// Parses a time stamp `mm:ss`, `mm:ss.f…` or `mm:ss:ff` into milliseconds.
fn parse_stamp(s: &str) -> Option<u64> {
    let s = s.trim();
    let (min, rest) = s.split_once(':')?;
    let minutes: u64 = min.trim().parse().ok().filter(|m| *m <= MAX_MINUTES)?;
    let (sec, frac) = match rest.find(['.', ':']) {
        Some(i) => (&rest[..i], Some(&rest[i + 1..])),
        None => (rest, None),
    };
    if sec.is_empty() || !sec.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let seconds: u64 = sec.parse().ok()?;
    if seconds >= 60 {
        return None;
    }
    let millis = match frac {
        None => 0,
        Some(f) if !f.is_empty() && f.len() <= 3 && f.bytes().all(|b| b.is_ascii_digit()) => {
            let v: u64 = f.parse().ok()?;
            match f.len() {
                1 => v * 100,
                2 => v * 10,
                _ => v,
            }
        }
        Some(_) => return None,
    };
    minutes.checked_mul(60_000)?.checked_add(seconds * 1000 + millis)
}

/// Whether `c` is written without spaces between words (CJK ideographs, kana, Hangul syllables).
fn is_cjk(c: char) -> bool {
    matches!(u32::from(c),
        0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0x20000..=0x2FFFF)
}

/// Splits a line into words, each with the whitespace that follows it; CJK characters become
/// words of their own.
fn tokenize(text: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut chars = text.trim().chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_whitespace() {
            if !current.is_empty() {
                current.push(' ');
                words.push(std::mem::take(&mut current));
            } else if let Some(last) = words.last_mut() {
                // A space after a CJK word.
                last.push(' ');
            }
            while chars.peek().is_some_and(|n| n.is_whitespace()) {
                chars.next();
            }
        } else if is_cjk(c) {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            current.push(c);
            // Marks and punctuation that follow stay with the character.
            while let Some(&n) = chars.peek() {
                if n.is_whitespace() || is_cjk(n) || n.is_alphanumeric() {
                    break;
                }
                current.push(n);
                chars.next();
            }
            words.push(std::mem::take(&mut current));
        } else {
            current.push(c);
        }
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

/// The number of syllables of a word: its groups of vowels (at least one); a CJK character is
/// one.
#[must_use]
pub fn syllables(word: &str) -> u64 {
    const VOWELS: &str = "aeiouyäöüáéíóúàèìòùâêîôûãõåæøœıаеёиоуыэюяіїєαεηιουωάέήίόύώ";
    let mut count = 0u64;
    let mut in_group = false;
    let mut letters = 0u64;
    for c in word.chars().flat_map(char::to_lowercase) {
        if is_cjk(c) {
            count += 1;
            in_group = false;
        } else if VOWELS.contains(c) {
            if !in_group {
                count += 1;
            }
            in_group = true;
        } else {
            if c.is_alphabetic() {
                letters += 1;
            }
            in_group = false;
        }
    }
    // A silent final "e" after a consonant ("love", "five", "file"; not "the" alone, not the
    // "-le" of "table").
    let tail: Vec<char> = word
        .trim_end_matches(|c: char| !c.is_alphabetic())
        .chars()
        .rev()
        .take(3)
        .flat_map(char::to_lowercase)
        .collect();
    if count > 1
        && tail.len() >= 3
        && tail[0] == 'e'
        && !VOWELS.contains(tail[1])
        && (tail[1] != 'l' || VOWELS.contains(tail[2]))
    {
        count -= 1;
    }
    if count == 0 && letters > 0 {
        // A script without the listed vowels (Arabic, Hebrew, Thai, ...): about one syllable per
        // three letters.
        count = letters.div_ceil(3);
    }
    count.max(1)
}

/// A line as read from the file, before the word times are known.
struct RawLine {
    start_ms: u64,
    /// `(start, text)` of the segments; the first starts with the line (`None`).
    segments: Vec<(Option<u64>, String)>,
}

/// Splits the text of a line at its word stamps `<mm:ss.xx>`.
fn segments(text: &str) -> Vec<(Option<u64>, String)> {
    let mut out: Vec<(Option<u64>, String)> = Vec::new();
    let mut start: Option<u64> = None;
    let mut current = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('<') {
        let Some(close) = rest[open..].find('>') else { break };
        let close = open + close;
        match parse_stamp(&rest[open + 1..close]) {
            Some(t) => {
                current.push_str(&rest[..open]);
                if !current.is_empty() || start.is_some() {
                    out.push((start, std::mem::take(&mut current)));
                }
                start = Some(t);
            }
            None => current.push_str(&rest[..=close]),
        }
        rest = &rest[close + 1..];
    }
    current.push_str(rest);
    out.push((start, current));
    out
}

/// Parses LRC text. `None` when it has no timed line with text (plain lyrics, or garbage).
#[must_use]
pub fn parse(text: &str) -> Option<Lyrics> {
    if text.len() > MAX_LRC_BYTES {
        return None;
    }
    let mut offset: i64 = 0;
    let mut raw: Vec<RawLine> = Vec::new();
    for line in text.lines() {
        let mut rest = line.trim_start_matches('\u{feff}').trim();
        let mut stamps: Vec<u64> = Vec::new();
        while let Some(tag) = rest.strip_prefix('[') {
            let Some(end) = tag.find(']') else { break };
            let inner = &tag[..end];
            if let Some(t) = parse_stamp(inner) {
                stamps.push(t);
            } else if let Some(v) = inner.strip_prefix("offset:") {
                offset = v.trim().trim_start_matches('+').parse().unwrap_or(offset);
            }
            rest = &tag[end + 1..];
        }
        for start_ms in stamps {
            raw.push(RawLine { start_ms, segments: segments(rest) });
        }
    }
    if offset != 0 {
        // A positive offset makes the lyrics come earlier.
        let shift = move |t: u64| {
            u64::try_from(i64::try_from(t).unwrap_or(i64::MAX).saturating_sub(offset).max(0)).unwrap_or(0)
        };
        for r in &mut raw {
            r.start_ms = shift(r.start_ms);
            for (s, _) in &mut r.segments {
                *s = s.map(shift);
            }
        }
    }
    raw.sort_by_key(|r| r.start_ms);
    let starts: Vec<u64> = raw.iter().map(|r| r.start_ms).collect();
    let mut word_timed = true;
    let mut lines = Vec::with_capacity(raw.len());
    for (i, r) in raw.into_iter().enumerate() {
        // The next line that starts later (several lines may share a start).
        let next = starts[i + 1..].iter().copied().find(|&s| s > r.start_ms);
        let timed = r.segments.iter().any(|(s, _)| s.is_some());
        let line = if timed { timed_line(r, next) } else { estimated_line(&r, next) };
        if !line.is_empty() && !timed {
            word_timed = false;
        }
        lines.push(line);
    }
    lines.iter().any(|l| !l.is_empty()).then_some(Lyrics { lines, word_timed })
}

/// A line of enhanced LRC: every segment is a word with its stamp; a last stamp without text
/// ends the line.
fn timed_line(r: RawLine, next: Option<u64>) -> Line {
    let mut words: Vec<Word> = Vec::new();
    let mut end: Option<u64> = None;
    for (start, text) in r.segments {
        let start = start.unwrap_or(r.start_ms).max(r.start_ms);
        if text.trim().is_empty() {
            if !words.is_empty() {
                end = Some(start);
            }
            continue;
        }
        let mut text = text.trim_start().to_owned();
        if text.ends_with(char::is_whitespace) {
            text = format!("{} ", text.trim_end());
        }
        words.push(Word { start_ms: start, text });
        end = None;
    }
    // Segments are shown as written: enhanced LRC often stamps syllables ("Hel", "lo "), which
    // then join into words. Without an end stamp the last one ends a little after it starts.
    let last_start = words.last().map_or(r.start_ms, |w| w.start_ms);
    let sung_end = last_start.saturating_add(MIN_SUNG_MS);
    let fallback_end = next.map_or(sung_end, |n| n.min(sung_end).max(last_start));
    Line { start_ms: r.start_ms, end_ms: end.unwrap_or(fallback_end).max(last_start), words }
}

/// A line without word stamps: the word times are estimated from the syllables.
fn estimated_line(r: &RawLine, next: Option<u64>) -> Line {
    let text: String = r.segments.iter().map(|(_, t)| t.as_str()).collect();
    let tokens = tokenize(&text);
    if tokens.is_empty() {
        return Line { start_ms: r.start_ms, end_ms: r.start_ms, words: Vec::new() };
    }
    let weights: Vec<u64> = tokens.iter().map(|t| syllables(t)).collect();
    let total: u64 = weights.iter().sum::<u64>().max(1);
    let available = next.map_or(LAST_LINE_MS, |n| n.saturating_sub(r.start_ms));
    let ceiling = (available * 9 / 10).max(1);
    let span = (total * SYLLABLE_MS).max(MIN_SUNG_MS).min(ceiling);
    let mut before = 0u64;
    let words = tokens
        .into_iter()
        .zip(&weights)
        .map(|(text, w)| {
            let start_ms = r.start_ms.saturating_add(span * before / total);
            before += w;
            Word { start_ms, text }
        })
        .collect();
    Line { start_ms: r.start_ms, end_ms: r.start_ms.saturating_add(span), words }
}

/// What is visible at a playback position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shown {
    /// A music break: before the first line, an empty line, or a long gap after a line.
    Break,
    /// Line `index` with its first `words` words sung (at least one).
    Line {
        /// Index into [`Lyrics::lines`].
        index: usize,
        /// The number of words sung so far.
        words: usize,
    },
}

/// What is visible at `pos_ms` and when that changes next (`None`: not before the end): the next
/// word, the end of the line's last word ([`Line::over_ms`], which [`crate::LyricsInfo::over`]
/// reports), the next line or a break.
#[must_use]
pub fn show(lyrics: &Lyrics, pos_ms: u64) -> (Shown, Option<u64>) {
    let lines = &lyrics.lines;
    let current = lines.partition_point(|l| l.start_ms <= pos_ms);
    let next_start = lines.get(current).map(|l| l.start_ms);
    let Some(index) = current.checked_sub(1) else {
        return (Shown::Break, next_start);
    };
    let line = &lines[index];
    if line.is_empty() {
        return (Shown::Break, next_start);
    }
    let linger_end = line.end_ms.saturating_add(LINGER_MS);
    let breaks = next_start.is_none_or(|n| n.saturating_sub(linger_end) >= BREAK_MIN_MS);
    if breaks && pos_ms >= linger_end {
        return (Shown::Break, next_start);
    }
    let words = line.words.partition_point(|w| w.start_ms <= pos_ms).max(1);
    let next_word = line.words.get(words).map(|w| w.start_ms);
    let next_break = breaks.then_some(linger_end);
    let candidates = [next_word, line.over_ms(next_start), next_break, next_start];
    let next = candidates.into_iter().flatten().filter(|&t| t > pos_ms).min();
    (Shown::Line { index, words }, next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamps() {
        assert_eq!(parse_stamp("01:02.34"), Some(62_340));
        assert_eq!(parse_stamp("01:02.3"), Some(62_300));
        assert_eq!(parse_stamp("01:02.345"), Some(62_345));
        assert_eq!(parse_stamp("01:02:34"), Some(62_340));
        assert_eq!(parse_stamp("1:02"), Some(62_000));
        assert_eq!(parse_stamp("123:00.00"), Some(7_380_000), "minutes beyond 59");
        assert_eq!(parse_stamp("307445734561825:51.10"), None, "P4v9-N2: absurd stamps are no stamps");
        assert_eq!(parse("[10080:00.00]last\n[10081:00.00]too late"), parse("[10080:00.00]last"));
        for bad in ["ar:Artist", "01:60.00", "01:02.3456", "x:01", "01:", "01:02.", "offset:100"] {
            assert_eq!(parse_stamp(bad), None, "{bad}");
        }
    }

    #[test]
    fn plain_lrc_with_tags_repeats_and_offset() {
        let text = "\u{feff}[ar:Someone]\n[ti:Song]\n[offset:+500]\n[00:10.00]Hello world\n\
                    [00:20.00][01:00.00]Chorus line here\n[00:30.00]\n[00:15.00]Out of order\nno stamp\n";
        let l = parse(text).unwrap();
        let starts: Vec<u64> = l.lines.iter().map(|l| l.start_ms).collect();
        assert_eq!(starts, [9_500, 14_500, 19_500, 29_500, 59_500], "offset +500 = earlier, sorted");
        assert_eq!(l.lines[0].text(), "Hello world");
        assert_eq!(l.lines[2].text(), "Chorus line here");
        assert_eq!(l.lines[4].text(), "Chorus line here", "two stamps repeat the line");
        assert!(l.lines[3].is_empty(), "an empty line is a break");
        assert!(!l.word_timed);
        let neg = parse("[offset:-250]\n[00:01.00]a").unwrap();
        assert_eq!(neg.lines[0].start_ms, 1_250);
    }

    #[test]
    fn plain_lyrics_and_garbage_are_no_synced_lyrics() {
        assert_eq!(parse("Just some lyrics\nwithout time stamps"), None);
        assert_eq!(parse("[ar:x]\n[00:01.00]\n[00:02.00]   "), None, "only empty lines");
        assert_eq!(parse(""), None);
        assert_eq!(parse(&"[00:01.00]x\n".repeat(MAX_LRC_BYTES / 4)), None, "too large");
    }

    #[test]
    fn estimated_words_follow_the_syllables_and_stay_before_the_next_line() {
        let l = parse("[00:10.00]I love wonderful music\n[00:20.00]next").unwrap();
        let line = &l.lines[0];
        let starts: Vec<u64> = line.words.iter().map(|w| w.start_ms).collect();
        // Syllables 1, 1, 3, 2: 7 × 280 ms = 1960 ms.
        assert_eq!(line.end_ms, 11_960);
        assert_eq!(starts, [10_000, 10_280, 10_560, 11_400]);
        assert_eq!(line.words[0].text, "I ");
        assert_eq!(line.words[3].text, "music");
        // A short gap squeezes the line into 90 % of it.
        let l = parse("[00:10.00]one two three four five six seven\n[00:11.00]x").unwrap();
        assert_eq!(l.lines[0].end_ms, 10_900);
        assert!(l.lines[0].words.windows(2).all(|w| w[0].start_ms <= w[1].start_ms));
        // The last line is sung within LAST_LINE_MS; a single short word takes MIN_SUNG_MS.
        let l = parse("[00:05.00]Oh").unwrap();
        assert_eq!(l.lines[0].end_ms, 5_000 + MIN_SUNG_MS);
    }

    #[test]
    fn cjk_characters_are_words() {
        let l = parse("[00:01.00]君の名は。 hello").unwrap();
        let words: Vec<&str> = l.lines[0].words.iter().map(|w| w.text.as_str()).collect();
        assert_eq!(words, ["君", "の", "名", "は。 ", "hello"]);
        assert_eq!(l.lines[0].text(), "君の名は。 hello");
        assert_eq!(syllables("君"), 1);
        assert_eq!(syllables("strength"), 1);
        assert_eq!(syllables("beautiful"), 3);
        assert_eq!(syllables("Mädchen"), 2);
        assert_eq!(syllables("..."), 1);
        assert_eq!(syllables("שלום"), 2, "no listed vowels: a syllable per three letters");
    }

    #[test]
    fn enhanced_lrc_uses_the_word_stamps() {
        let l = parse("[00:10.00]<00:10.00>Hel<00:10.40>lo <00:11.00>world <00:12.50>\n[00:20.00]x").unwrap();
        let line = &l.lines[0];
        let words: Vec<(u64, &str)> = line.words.iter().map(|w| (w.start_ms, w.text.as_str())).collect();
        assert_eq!(words, [(10_000, "Hel"), (10_400, "lo "), (11_000, "world ")]);
        assert_eq!(line.text(), "Hello world");
        assert_eq!(line.end_ms, 12_500, "the closing stamp ends the line");
        assert!(!l.word_timed, "the second line has no word stamps");
        let only = parse("[00:01.00]<00:01.00>a <00:02.00>b").unwrap();
        assert!(only.word_timed);
        assert_eq!(only.lines[0].end_ms, 2_000 + MIN_SUNG_MS);
        // Text before the first stamp starts with the line; a bad stamp is text.
        let l = parse("[00:05.00]Oh <00:06.00>yeah <x>").unwrap();
        let words: Vec<(u64, &str)> = l.lines[0].words.iter().map(|w| (w.start_ms, w.text.as_str())).collect();
        assert_eq!(words, [(5_000, "Oh "), (6_000, "yeah <x>")]);
    }

    #[test]
    fn words_appear_when_they_are_sung() {
        let l = parse("[00:10.00]<00:10.00>one <00:11.00>two <00:12.00>three <00:13.00>\n[00:15.00]four").unwrap();
        assert_eq!(show(&l, 0), (Shown::Break, Some(10_000)), "intro");
        assert_eq!(show(&l, 10_000), (Shown::Line { index: 0, words: 1 }, Some(11_000)));
        assert_eq!(show(&l, 11_500), (Shown::Line { index: 0, words: 2 }, Some(12_000)));
        assert_eq!(show(&l, 12_500), (Shown::Line { index: 0, words: 3 }, Some(13_000)), "the end of the last word");
        assert_eq!(show(&l, 13_000), (Shown::Line { index: 0, words: 3 }, Some(15_000)), "next line within the linger");
        assert_eq!(l.lines[0].over_ms(Some(15_000)), Some(13_000), "the end stamp, before the next line");
        assert_eq!(l.lines[0].sung(2), "one two");
        assert_eq!(show(&l, 15_000).0, Shown::Line { index: 1, words: 1 });
    }

    /// P9v11-N1: a line that ends only where the next one starts is over shortly before it, but
    /// not before half of its last word's time.
    #[test]
    fn lines_ending_at_the_next_line_are_over_before_it() {
        // An end stamp on the next line's start.
        let l = parse("[00:10.00]<00:10.00>one <00:11.00>two <00:12.00>\n[00:12.00]three").unwrap();
        assert_eq!(l.lines[0].over_ms(Some(12_000)), Some(12_000 - OVER_LEAD_MS));
        assert_eq!(show(&l, 11_500), (Shown::Line { index: 0, words: 2 }, Some(11_750)));
        // No end stamp and the next line 400 ms after the last word: over 200 ms after it.
        let l = parse("[00:10.00]<00:10.00>one <00:10.50>two\n[00:10.90]three four").unwrap();
        assert_eq!(l.lines[0].end_ms, 10_900);
        assert_eq!(l.lines[0].over_ms(Some(10_900)), Some(10_700));
        // An end stamp 20 ms before the next line: the lead as well (P9v12-N1).
        let l = parse("[00:10.00]<00:10.00>one <00:11.00>two <00:11.98>\n[00:12.00]three").unwrap();
        assert_eq!(l.lines[0].over_ms(Some(12_000)), Some(12_000 - OVER_LEAD_MS));
        // The next line starts with the last word: never over; empty lines are never over.
        let l = parse("[00:10.00]<00:10.00>one <00:10.50>two\n[00:10.50]three").unwrap();
        assert_eq!(l.lines[0].over_ms(Some(10_500)), None);
        assert_eq!(Line { start_ms: 0, end_ms: 0, words: Vec::new() }.over_ms(None), None);
        // The last line: at its end.
        let l = parse("[00:10.00]one two").unwrap();
        assert_eq!(l.lines[0].over_ms(None), Some(l.lines[0].end_ms));
    }

    #[test]
    fn long_gaps_and_empty_lines_are_breaks() {
        let l = parse("[00:10.00]<00:10.00>one <00:11.00>\n[00:30.00]two\n[00:40.00]\n[00:50.00]three").unwrap();
        // Sung until 11 s, shown until 14 s, then a break until the next line.
        assert_eq!(show(&l, 12_000), (Shown::Line { index: 0, words: 1 }, Some(14_000)));
        assert_eq!(show(&l, 14_000), (Shown::Break, Some(30_000)));
        assert_eq!(show(&l, 41_000), (Shown::Break, Some(50_000)), "empty line");
        // After the last line: a break once it has lingered.
        let (shown, next) = show(&l, 50_100);
        assert_eq!(shown, Shown::Line { index: 3, words: 1 });
        assert!(next.is_some());
        assert_eq!(show(&l, 50_000 + LAST_LINE_MS + LINGER_MS), (Shown::Break, None));
    }

    #[test]
    fn jumps_are_just_other_positions() {
        let l = parse("[00:01.00]a b c\n[00:05.00]d e f\n[00:09.00]g h i").unwrap();
        assert!(matches!(show(&l, 9_100).0, Shown::Line { index: 2, .. }));
        assert!(matches!(show(&l, 1_100).0, Shown::Line { index: 0, .. }), "seeking back");
    }
}
