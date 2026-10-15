//! The raw TOML editor: the complete file as text, syntax-checked before it is applied. The
//! text and its rules for saving live in [`crate::raw_text`].

use eframe::egui::{self, Color32, FontId, RichText, TextFormat, Ui, text::LayoutJob};

use crate::raw_text::{self, RawText};
use crate::strings as s;

use super::widgets::{self, Ctx};

pub(crate) fn page(ui: &mut Ui, ctx: &mut Ctx<'_>, raw: &mut RawText) {
    widgets::page_title(ui, s::PAGE_ADVANCED, Some(s::RAW_INTRO));
    raw.sync(ctx.doc);
    let check = raw.check();
    let stale = raw.is_stale(ctx.doc);
    // The rows above the editor always have the same height, so the editor does not move (and
    // keeps the keyboard focus) when the text becomes valid or invalid while typing.
    ui.horizontal(|ui| {
        if ui.add_enabled(raw.has_unapplied() && check.is_ok(), egui::Button::new(s::RAW_APPLY)).clicked()
            && let Err(e) = raw.apply(ctx.doc)
        {
            ctx.error(e);
        }
        if ui.add_enabled(raw.has_unapplied(), egui::Button::new(s::RAW_REVERT)).clicked() {
            raw.revert();
        }
        match &check {
            Ok(()) => {
                ui.label(RichText::new(s::RAW_SYNTAX_OK).color(widgets::OK));
            }
            Err(e) => {
                let summary = RichText::new(format!("⛔ {}", raw_text::summary(e))).color(widgets::ERROR);
                ui.add(egui::Label::new(summary).truncate()).on_hover_text(RichText::new(e).monospace());
            }
        }
    });
    ui.horizontal(|ui| {
        if stale {
            ui.label(RichText::new(s::RAW_STALE).color(widgets::WARNING));
        } else if raw.has_unapplied() {
            ui.label(RichText::new(s::RAW_UNAPPLIED).weak());
        } else {
            ui.label(RichText::new(s::RAW_IN_SYNC).weak());
        }
    });
    let dark = ui.visuals().dark_mode;
    let mut layouter = |ui: &Ui, text: &dyn egui::TextBuffer, wrap_width: f32| {
        let mut job = highlight(text.as_str(), dark);
        job.wrap.max_width = wrap_width;
        ui.fonts_mut(|f| f.layout_job(job))
    };
    egui::ScrollArea::vertical().id_salt("raw").show(ui, |ui| {
        let resp = ui.add(
            egui::TextEdit::multiline(raw.text_mut())
                .id(egui::Id::new("tessera-settings-raw-toml"))
                .code_editor()
                .desired_width(f32::INFINITY)
                .desired_rows(30)
                .layouter(&mut layouter),
        );
        if resp.changed() {
            raw.mark_edited();
        }
    });
    // The full message (with the line and a pointer to the column) below the editor.
    if let Err(e) = &check {
        ui.label(RichText::new(e).monospace().color(widgets::ERROR));
    }
}

/// Colours of the highlighter.
struct Palette {
    comment: Color32,
    header: Color32,
    key: Color32,
    string: Color32,
    other: Color32,
}

fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            comment: Color32::from_rgb(0x7f, 0x84, 0x9c),
            header: Color32::from_rgb(0x89, 0xb4, 0xfa),
            key: Color32::from_rgb(0xf5, 0xc2, 0xe7),
            string: Color32::from_rgb(0xa6, 0xe3, 0xa1),
            other: Color32::from_rgb(0xcd, 0xd6, 0xf4),
        }
    } else {
        Palette {
            comment: Color32::from_rgb(0x6c, 0x6f, 0x85),
            header: Color32::from_rgb(0x1e, 0x66, 0xf5),
            key: Color32::from_rgb(0x88, 0x39, 0xef),
            string: Color32::from_rgb(0x40, 0xa0, 0x2b),
            other: Color32::from_rgb(0x4c, 0x4f, 0x69),
        }
    }
}

/// Splits one line into highlighted spans: (byte range, kind).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Span {
    Comment,
    Header,
    Key,
    String,
    Other,
}

fn line_spans(line: &str) -> Vec<(usize, usize, Span)> {
    let mut out = Vec::new();
    let trimmed = line.trim_start();
    let indent = line.len() - trimmed.len();
    if trimmed.starts_with('#') {
        return vec![(0, line.len(), Span::Comment)];
    }
    if trimmed.starts_with('[') {
        let end = trimmed.find('#').map_or(line.len(), |i| indent + i);
        out.push((0, end, Span::Header));
        if end < line.len() {
            out.push((end, line.len(), Span::Comment));
        }
        return out;
    }
    // key = value # comment (strings may contain '#').
    let bytes = line.as_bytes();
    let mut i = 0;
    let mut start = 0;
    let mut in_key = line.contains('=');
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let c = bytes[i];
        match quote {
            Some(q) => {
                if c == b'\\' && q == b'"' {
                    i += 1;
                } else if c == q {
                    out.push((start, i + 1, Span::String));
                    start = i + 1;
                    quote = None;
                }
            }
            None if in_key && c == b'=' => {
                out.push((start, i, Span::Key));
                start = i;
                in_key = false;
            }
            None if !in_key && (c == b'"' || c == b'\'') => {
                if start < i {
                    out.push((start, i, Span::Other));
                }
                start = i;
                quote = Some(c);
            }
            None if !in_key && c == b'#' => {
                if start < i {
                    out.push((start, i, Span::Other));
                }
                out.push((i, line.len(), Span::Comment));
                return out;
            }
            None => {}
        }
        i += 1;
    }
    if start < line.len() {
        let kind = if quote.is_some() { Span::String } else { Span::Other };
        out.push((start, line.len(), kind));
    }
    out
}

/// A layout job with TOML syntax colours.
fn highlight(text: &str, dark: bool) -> LayoutJob {
    let p = palette(dark);
    let font = FontId::monospace(13.0);
    let mut job = LayoutJob::default();
    for line in text.split_inclusive('\n') {
        let content = line.strip_suffix('\n').unwrap_or(line);
        for (a, b, kind) in line_spans(content) {
            let color = match kind {
                Span::Comment => p.comment,
                Span::Header => p.header,
                Span::Key => p.key,
                Span::String => p.string,
                Span::Other => p.other,
            };
            if let Some(part) = content.get(a..b) {
                job.append(part, 0.0, TextFormat::simple(font.clone(), color));
            }
        }
        if line.ends_with('\n') {
            job.append("\n", 0.0, TextFormat::simple(font.clone(), p.other));
        }
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans() {
        assert_eq!(line_spans("# hi"), vec![(0, 4, Span::Comment)]);
        assert_eq!(line_spans("[bar] # x"), vec![(0, 6, Span::Header), (6, 9, Span::Comment)]);
        let s = line_spans("a = \"x # y\" # c");
        assert_eq!(s[0], (0, 2, Span::Key));
        assert!(s.contains(&(4, 11, Span::String)), "{s:?}");
        assert_eq!(s.last(), Some(&(12, 15, Span::Comment)));
    }

    #[test]
    fn highlight_keeps_the_text() {
        let text = "# c\n[a]\nk = 'v' # x\nn = [1, \"2\"]\n\nunterminated = \"abc\n";
        let job = highlight(text, true);
        assert_eq!(job.text, text);
        let job = highlight(text, false);
        assert_eq!(job.text, text);
    }
}
