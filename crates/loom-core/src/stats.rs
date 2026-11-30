use pulldown_cmark::{Event, Options, Parser, Tag};

use crate::frontmatter::split_frontmatter;

/// Real-time text statistics for a Markdown scene or lore note.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TextStats {
    pub words: usize,
    pub chars: usize,
    pub chars_no_spaces: usize,
    pub paragraphs: usize,
    pub lines: usize,
    pub reading_minutes: usize,
}

impl TextStats {
    /// Computes prose statistics on a raw Markdown document.
    ///
    /// - Strips YAML Frontmatter before counting so metadata doesn't inflate word count.
    /// - Uses `pulldown-cmark` so Markdown markers (`**`, `#`, `***`) are excluded.
    /// - Resolves `[[Target|Alias]]` WikiLinks to their displayed text (`Alias` or `Target`).
    pub fn compute(raw_markdown: &str) -> Self {
        let (_frontmatter, body) = split_frontmatter(raw_markdown);
        let lines = if body.is_empty() {
            0
        } else {
            body.lines().count()
        };

        let normalized = normalize_wikilinks(body);
        let parser = Parser::new_ext(
            &normalized,
            Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES,
        );

        let mut words = 0usize;
        let mut chars = 0usize;
        let mut chars_no_spaces = 0usize;
        let mut paragraphs = 0usize;

        for event in parser {
            match event {
                Event::Start(Tag::Paragraph) => {
                    paragraphs += 1;
                }
                Event::Text(text) | Event::Code(text) => {
                    words += count_prose_words(&text);
                    for ch in text.chars() {
                        chars += 1;
                        if !ch.is_whitespace() {
                            chars_no_spaces += 1;
                        }
                    }
                }
                Event::SoftBreak | Event::HardBreak => {
                    chars += 1;
                }
                _ => {}
            }
        }

        // Standard novel reading pace: ~225 words per minute (minimum 1 min when non-empty).
        let reading_minutes = if words == 0 {
            0
        } else {
            words.div_ceil(225)
        };

        Self {
            words,
            chars,
            chars_no_spaces,
            paragraphs,
            lines,
            reading_minutes,
        }
    }
}

/// Counts words in prose text, treating em-dashes (`—`) and double-hyphens (`--`)
/// as word separators (`"diam—lalu"` -> 2 words instead of 1).
pub fn count_prose_words(text: &str) -> usize {
    text.split(|c: char| c.is_whitespace() || c == '—' || c == '–')
        .flat_map(|token| token.split("--"))
        .filter(|token| token.chars().any(|c| c.is_alphanumeric()))
        .count()
}

/// Replaces `[[Target|Alias]]` with `Alias` and `[[Target]]` with `Target` for accurate word counting.
pub fn normalize_wikilinks(input: &str) -> String {
    if !input.contains("[[") {
        return input.to_string();
    }

    let mut out = String::with_capacity(input.len());
    let mut rest = input;

    while let Some(start) = rest.find("[[") {
        out.push_str(&rest[..start]);
        let after_open = &rest[start + 2..];
        if let Some(end) = after_open.find("]]") {
            let inner = &after_open[..end];
            if !inner.contains('\n') {
                let display = match inner.split_once('|') {
                    Some((_target, alias)) if !alias.trim().is_empty() => alias.trim(),
                    _ => inner.trim(),
                };
                out.push_str(display);
                rest = &after_open[end + 2..];
                continue;
            }
        }
        // Unclosed `[[` or newline inside brackets: emit literally.
        out.push_str("[[");
        rest = after_open;
    }

    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_frontmatter_and_markdown_syntax_and_resolves_wikilinks() {
        let md = "\
---
title: Pertemuan Awal
status: first_draft
synopsis: Catatan metadata yang tidak boleh dihitung.
---

# Bab Satu

**[[Arya Wijaya|Arya]]** melangkah menuju [[Pelabuhan Kabut]]—tanpa menoleh.

***

Ia berbisik, *\"Kita berangkat sekarang.\"*
";
        let stats = TextStats::compute(md);
        // Heading: "Bab" "Satu" (2)
        // Para 1: "Arya" "melangkah" "menuju" "Pelabuhan" "Kabut" "tanpa" "menoleh." (7)
        // Para 2: "Ia" "berbisik," "\"Kita" "berangkat" "sekarang.\"" (5)
        // Total = 14 words, 2 paragraphs (heading is Tag::Heading, horizontal rule is Rule).
        assert_eq!(stats.words, 14);
        assert_eq!(stats.paragraphs, 2);
        assert_eq!(stats.reading_minutes, 1);
    }
}
