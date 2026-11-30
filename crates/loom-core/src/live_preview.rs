use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use crate::frontmatter::split_frontmatter;
use crate::wikilinks::extract_links_and_tags;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LivePreviewKind {
    /// Raw YAML frontmatter block (`---\n...\n---\n`) at top of document.
    FrontmatterBlock,
    /// Markdown syntax delimiter (`**`, `*`, `# `, `<u>`, `</u>`, `~~`, `` ` ``, `[[Target|`, `]]`)
    /// hidden in Hybrid Live-Preview except on the active cursor line.
    SyntaxMarker,
    Heading1,
    Heading2,
    Heading3,
    Strong,
    Emphasis,
    Underline,
    Strikethrough,
    InlineCode,
    BlockQuote,
    WikiLinkText,
    Hashtag,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LivePreviewSpan {
    pub kind: LivePreviewKind,
    /// Inclusive start, exclusive end in Unicode scalar (`char`) offsets for `GtkTextBuffer::iter_at_offset`.
    pub start_char: usize,
    pub end_char: usize,
    /// 0-based line span `[start_line, end_line]` inside the document.
    pub start_line: usize,
    pub end_line: usize,
}

struct OffsetMapper {
    /// For each byte index that starts a UTF-8 char, maps via binary search on `char_byte_starts`.
    char_byte_starts: Vec<usize>,
    newline_bytes: Vec<usize>,
    total_len: usize,
}

impl OffsetMapper {
    fn new(text: &str) -> Self {
        let mut char_byte_starts = Vec::with_capacity(text.len());
        let mut newline_bytes = Vec::new();
        for (byte_idx, ch) in text.char_indices() {
            char_byte_starts.push(byte_idx);
            if ch == '\n' {
                newline_bytes.push(byte_idx);
            }
        }
        Self {
            char_byte_starts,
            newline_bytes,
            total_len: text.len(),
        }
    }

    fn byte_to_char(&self, byte_idx: usize) -> usize {
        if byte_idx >= self.total_len {
            return self.char_byte_starts.len();
        }
        match self.char_byte_starts.binary_search(&byte_idx) {
            Ok(char_idx) => char_idx,
            Err(insert_pos) => insert_pos,
        }
    }

    fn byte_to_line(&self, byte_idx: usize) -> usize {
        match self.newline_bytes.binary_search(&byte_idx) {
            Ok(nl_idx) => nl_idx,
            Err(nl_count_before) => nl_count_before,
        }
    }

    fn make_span(
        &self,
        kind: LivePreviewKind,
        start_byte: usize,
        end_byte: usize,
    ) -> Option<LivePreviewSpan> {
        if start_byte >= end_byte || end_byte > self.total_len {
            return None;
        }
        let start_char = self.byte_to_char(start_byte);
        let end_char = self.byte_to_char(end_byte);
        if start_char >= end_char {
            return None;
        }
        let start_line = self.byte_to_line(start_byte);
        let end_line = self.byte_to_line(end_byte.saturating_sub(1));
        Some(LivePreviewSpan {
            kind,
            start_char,
            end_char,
            start_line,
            end_line,
        })
    }
}

/// Computes character-offset formatting and syntax-hiding spans for Hybrid Live-Preview in `GtkSourceView 5`.
pub fn compute_live_preview_spans(raw_markdown: &str) -> Vec<LivePreviewSpan> {
    if raw_markdown.is_empty() {
        return Vec::new();
    }

    let mapper = OffsetMapper::new(raw_markdown);
    let mut spans = Vec::new();

    let (raw_fm, body) = split_frontmatter(raw_markdown);
    let body_offset = if raw_fm.is_some() {
        let fm_end = raw_markdown.len().saturating_sub(body.len());
        if let Some(fm_span) = mapper.make_span(LivePreviewKind::FrontmatterBlock, 0, fm_end) {
            spans.push(fm_span);
        }
        fm_end
    } else {
        0
    };

    let parser = Parser::new_ext(body, Options::ENABLE_STRIKETHROUGH).into_offset_iter();
    let mut open_underline: Option<(usize, usize)> = None;

    for (event, rel_range) in parser {
        let abs_start = body_offset + rel_range.start;
        let abs_end = body_offset + rel_range.end;
        if abs_start >= abs_end || abs_end > raw_markdown.len() {
            continue;
        }
        let slice = &raw_markdown[abs_start..abs_end];

        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                let kind = match level {
                    HeadingLevel::H1 => LivePreviewKind::Heading1,
                    HeadingLevel::H2 => LivePreviewKind::Heading2,
                    _ => LivePreviewKind::Heading3,
                };
                if let Some(s) = mapper.make_span(kind, abs_start, abs_end) {
                    spans.push(s);
                }
                // Hide leading ATX `# ` marker on inactive lines.
                let hash_bytes = slice.bytes().take_while(|&b| b == b'#').count();
                if hash_bytes > 0 {
                    let space_bytes = slice[hash_bytes..]
                        .bytes()
                        .take_while(|&b| b == b' ')
                        .count();
                    let marker_len = hash_bytes + space_bytes;
                    if marker_len < slice.len() {
                        if let Some(m) = mapper.make_span(
                            LivePreviewKind::SyntaxMarker,
                            abs_start,
                            abs_start + marker_len,
                        ) {
                            spans.push(m);
                        }
                    }
                }
            }

            Event::Start(Tag::Strong) => {
                if let Some(s) = mapper.make_span(LivePreviewKind::Strong, abs_start, abs_end) {
                    spans.push(s);
                }
                if ((slice.starts_with("**") && slice.ends_with("**"))
                    || (slice.starts_with("__") && slice.ends_with("__")))
                    && slice.len() > 4
                {
                    if let Some(m1) =
                        mapper.make_span(LivePreviewKind::SyntaxMarker, abs_start, abs_start + 2)
                    {
                        spans.push(m1);
                    }
                    if let Some(m2) =
                        mapper.make_span(LivePreviewKind::SyntaxMarker, abs_end - 2, abs_end)
                    {
                        spans.push(m2);
                    }
                }
            }

            Event::Start(Tag::Emphasis) => {
                if let Some(s) = mapper.make_span(LivePreviewKind::Emphasis, abs_start, abs_end) {
                    spans.push(s);
                }
                if ((slice.starts_with('*') && slice.ends_with('*'))
                    || (slice.starts_with('_') && slice.ends_with('_')))
                    && slice.len() > 2
                {
                    if let Some(m1) =
                        mapper.make_span(LivePreviewKind::SyntaxMarker, abs_start, abs_start + 1)
                    {
                        spans.push(m1);
                    }
                    if let Some(m2) =
                        mapper.make_span(LivePreviewKind::SyntaxMarker, abs_end - 1, abs_end)
                    {
                        spans.push(m2);
                    }
                }
            }

            Event::Start(Tag::Strikethrough) => {
                if let Some(s) =
                    mapper.make_span(LivePreviewKind::Strikethrough, abs_start, abs_end)
                {
                    spans.push(s);
                }
                if slice.starts_with("~~") && slice.ends_with("~~") && slice.len() > 4 {
                    if let Some(m1) =
                        mapper.make_span(LivePreviewKind::SyntaxMarker, abs_start, abs_start + 2)
                    {
                        spans.push(m1);
                    }
                    if let Some(m2) =
                        mapper.make_span(LivePreviewKind::SyntaxMarker, abs_end - 2, abs_end)
                    {
                        spans.push(m2);
                    }
                }
            }

            Event::Code(_) => {
                if let Some(s) = mapper.make_span(LivePreviewKind::InlineCode, abs_start, abs_end) {
                    spans.push(s);
                }
                let ticks = slice.bytes().take_while(|&b| b == b'`').count();
                if ticks > 0 && slice.len() > ticks * 2 {
                    if let Some(m1) = mapper.make_span(
                        LivePreviewKind::SyntaxMarker,
                        abs_start,
                        abs_start + ticks,
                    ) {
                        spans.push(m1);
                    }
                    if let Some(m2) =
                        mapper.make_span(LivePreviewKind::SyntaxMarker, abs_end - ticks, abs_end)
                    {
                        spans.push(m2);
                    }
                }
            }

            Event::Start(Tag::BlockQuote(_)) => {
                if let Some(s) = mapper.make_span(LivePreviewKind::BlockQuote, abs_start, abs_end) {
                    spans.push(s);
                }
            }

            Event::InlineHtml(html) => {
                if html.eq_ignore_ascii_case("<u>") {
                    open_underline = Some((abs_start, abs_end));
                } else if html.eq_ignore_ascii_case("</u>") {
                    if let Some((u_start, u_open_end)) =
                        open_underline.take().filter(|&(_, end)| abs_start > end)
                    {
                        if let Some(s) =
                            mapper.make_span(LivePreviewKind::Underline, u_start, abs_end)
                        {
                            spans.push(s);
                        }
                        if let Some(m1) =
                            mapper.make_span(LivePreviewKind::SyntaxMarker, u_start, u_open_end)
                        {
                            spans.push(m1);
                        }
                        if let Some(m2) =
                            mapper.make_span(LivePreviewKind::SyntaxMarker, abs_start, abs_end)
                        {
                            spans.push(m2);
                        }
                    }
                }
            }

            Event::End(TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::BlockQuote(_)) => {
                open_underline = None;
            }

            _ => {}
        }
    }

    // Add WikiLink & Hashtag spans (hiding `[[Target|` and `]]` when inactive!)
    let extracted = extract_links_and_tags(raw_markdown);
    for link in extracted.wikilinks {
        let (b_start, b_end) = link.byte_range;
        let link_slice = &raw_markdown[b_start..b_end];
        if link.alias.is_some() {
            if let Some(pipe_rel) = link_slice.find('|') {
                let prefix_end = b_start + pipe_rel + 1;
                let text_end = b_end.saturating_sub(2);
                if let Some(m1) =
                    mapper.make_span(LivePreviewKind::SyntaxMarker, b_start, prefix_end)
                {
                    spans.push(m1);
                }
                if let Some(txt) =
                    mapper.make_span(LivePreviewKind::WikiLinkText, prefix_end, text_end)
                {
                    spans.push(txt);
                }
                if let Some(m2) = mapper.make_span(LivePreviewKind::SyntaxMarker, text_end, b_end) {
                    spans.push(m2);
                }
                continue;
            }
        }

        // Plain `[[Target]]`: hide `[[` and `]]`, style `Target`.
        if b_end >= b_start + 4 {
            if let Some(m1) = mapper.make_span(LivePreviewKind::SyntaxMarker, b_start, b_start + 2)
            {
                spans.push(m1);
            }
            if let Some(txt) =
                mapper.make_span(LivePreviewKind::WikiLinkText, b_start + 2, b_end - 2)
            {
                spans.push(txt);
            }
            if let Some(m2) = mapper.make_span(LivePreviewKind::SyntaxMarker, b_end - 2, b_end) {
                spans.push(m2);
            }
        }
    }

    for tag in extracted.tags {
        if let Some(s) =
            mapper.make_span(LivePreviewKind::Hashtag, tag.byte_range.0, tag.byte_range.1)
        {
            spans.push(s);
        }
    }

    spans
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_multibyte_prose_and_wikilink_aliases_to_exact_char_offsets() {
        let doc = "Ia diam—lalu **berbisik** pada [[Arya Wijaya|Arya]].\n";
        let chars: Vec<char> = doc.chars().collect();
        let spans = compute_live_preview_spans(doc);

        let strong = spans
            .iter()
            .find(|s| s.kind == LivePreviewKind::Strong)
            .expect("strong span");
        let strong_str: String = chars[strong.start_char..strong.end_char].iter().collect();
        assert_eq!(strong_str, "**berbisik**");

        let wl = spans
            .iter()
            .find(|s| s.kind == LivePreviewKind::WikiLinkText)
            .expect("wikilink text span");
        let wl_str: String = chars[wl.start_char..wl.end_char].iter().collect();
        assert_eq!(wl_str, "Arya");

        let u_spans = compute_live_preview_spans("Janji <u>rahasia</u> itu.\n");
        assert!(u_spans.iter().any(|s| s.kind == LivePreviewKind::Underline));
    }
}
