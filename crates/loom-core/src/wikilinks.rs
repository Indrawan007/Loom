use crate::frontmatter::split_frontmatter;
use crate::stats::normalize_wikilinks;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WikiLinkOccurrence {
    pub target: String,
    pub target_norm: String,
    pub alias: Option<String>,
    pub byte_range: (usize, usize),
    pub char_range: (usize, usize),
    /// 1-based line number inside the full Markdown document.
    pub line_number: usize,
    /// Clean prose context snippet for the Backlinks inspector panel.
    pub context_snippet: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagOccurrence {
    pub tag: String,
    pub byte_range: (usize, usize),
    pub char_range: (usize, usize),
    pub line_number: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExtractedLinksAndTags {
    pub wikilinks: Vec<WikiLinkOccurrence>,
    pub tags: Vec<TagOccurrence>,
}

/// Active `[[...` autocomplete query detected at the editor cursor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenWikiLinkQuery {
    /// Character offset of the opening `[[` inside the full document.
    pub open_char_offset: usize,
    /// Character offset of the cursor inside the full document.
    pub cursor_char_offset: usize,
    /// Query typed after `[[` (before any `|`).
    pub query: String,
}

/// Normalizes a WikiLink target or title into a canonical lookup key (`"Arya Wijaya"` -> `"arya-wijaya"`).
pub fn normalize_link_key(input: &str) -> String {
    let trimmed = input
        .trim()
        .trim_end_matches(".md")
        .trim_end_matches(".markdown");
    let mapped: String = trimmed
        .chars()
        .map(|c| {
            if c.is_alphanumeric() {
                for lower in c.to_lowercase() {
                    return lower;
                }
                c
            } else {
                '-'
            }
        })
        .collect();

    mapped
        .split('-')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

/// Extracts all `[[WikiLinks]]` (including `[[Target|Alias]]`) and `#tags` outside YAML frontmatter and code blocks.
pub fn extract_links_and_tags(raw_markdown: &str) -> ExtractedLinksAndTags {
    let (raw_fm, body) = split_frontmatter(raw_markdown);
    let body_byte_start = if raw_fm.is_some() {
        raw_markdown.len().saturating_sub(body.len())
    } else {
        0
    };

    let prefix_chars = raw_markdown[..body_byte_start].chars().count();
    let prefix_lines = raw_markdown[..body_byte_start]
        .bytes()
        .filter(|&b| b == b'\n')
        .count();

    let mut wikilinks = Vec::new();
    let mut tags = Vec::new();

    let mut in_fence = false;
    let mut line_byte_offset = body_byte_start;
    let mut line_char_offset = prefix_chars;
    let mut line_idx = prefix_lines; // 0-based; +1 for 1-based line_number

    for raw_line in body.split_inclusive('\n') {
        line_idx += 1;
        let line_no_nl = raw_line.trim_end_matches(['\r', '\n']);
        let trimmed_start = line_no_nl.trim_start();

        if trimmed_start.starts_with("```") || trimmed_start.starts_with("~~~") {
            in_fence = !in_fence;
            line_byte_offset += raw_line.len();
            line_char_offset += raw_line.chars().count();
            continue;
        }

        if !in_fence {
            scan_line_for_links_and_tags(
                line_no_nl,
                line_byte_offset,
                line_char_offset,
                line_idx,
                &mut wikilinks,
                &mut tags,
            );
        }

        line_byte_offset += raw_line.len();
        line_char_offset += raw_line.chars().count();
    }

    ExtractedLinksAndTags { wikilinks, tags }
}

fn scan_line_for_links_and_tags(
    line: &str,
    line_byte_base: usize,
    line_char_base: usize,
    line_number: usize,
    out_links: &mut Vec<WikiLinkOccurrence>,
    out_tags: &mut Vec<TagOccurrence>,
) {
    let chars: Vec<(usize, char)> = line.char_indices().collect();
    let n = chars.len();
    let mut i = 0usize;
    let mut in_inline_code = false;

    let clean_context = build_context_snippet(line);

    while i < n {
        let (byte_pos, ch) = chars[i];

        if ch == '`' {
            in_inline_code = !in_inline_code;
            i += 1;
            continue;
        }

        if in_inline_code {
            i += 1;
            continue;
        }

        // 1. Check `[[WikiLink]]` or `[[Target|Alias]]`
        if ch == '[' && i + 1 < n && chars[i + 1].1 == '[' {
            let mut close_idx = None;
            let mut j = i + 2;
            while j + 1 < n {
                if chars[j].1 == ']' && chars[j + 1].1 == ']' {
                    close_idx = Some(j);
                    break;
                }
                j += 1;
            }

            if let Some(end_char_i) = close_idx {
                let inner_byte_start = chars[i + 2].0;
                let inner_byte_end = chars[end_char_i].0;
                let inner = &line[inner_byte_start..inner_byte_end];

                let (raw_target, alias) = match inner.split_once('|') {
                    Some((t, a)) => {
                        let clean_a = a.trim();
                        (
                            t.trim(),
                            if clean_a.is_empty() {
                                None
                            } else {
                                Some(clean_a.to_string())
                            },
                        )
                    }
                    None => (inner.trim(), None),
                };

                if !raw_target.is_empty() {
                    let full_end_byte = if end_char_i + 2 < n {
                        chars[end_char_i + 2].0
                    } else {
                        line.len()
                    };
                    out_links.push(WikiLinkOccurrence {
                        target: raw_target.to_string(),
                        target_norm: normalize_link_key(raw_target),
                        alias,
                        byte_range: (line_byte_base + byte_pos, line_byte_base + full_end_byte),
                        char_range: (line_char_base + i, line_char_base + end_char_i + 2),
                        line_number,
                        context_snippet: clean_context.clone(),
                    });
                }

                i = end_char_i + 2;
                continue;
            }
        }

        // 2. Check `#tag` (must follow start-of-line or whitespace, and first char must be alphabetic or `_`)
        if ch == '#' {
            let prev_ok = i == 0 || chars[i - 1].1.is_whitespace();
            if prev_ok && i + 1 < n {
                let first_tag_ch = chars[i + 1].1;
                if first_tag_ch.is_alphabetic() || first_tag_ch == '_' {
                    let mut end_i = i + 2;
                    while end_i < n {
                        let tc = chars[end_i].1;
                        if tc.is_alphanumeric() || matches!(tc, '-' | '_' | '/') {
                            end_i += 1;
                        } else {
                            break;
                        }
                    }

                    let tag_start_byte = chars[i + 1].0;
                    let tag_end_byte = if end_i < n {
                        chars[end_i].0
                    } else {
                        line.len()
                    };
                    let tag_name = &line[tag_start_byte..tag_end_byte];

                    out_tags.push(TagOccurrence {
                        tag: tag_name.to_lowercase(),
                        byte_range: (line_byte_base + byte_pos, line_byte_base + tag_end_byte),
                        char_range: (line_char_base + i, line_char_base + end_i),
                        line_number,
                    });

                    i = end_i;
                    continue;
                }
            }
        }

        i += 1;
    }
}

fn build_context_snippet(line: &str) -> String {
    let cleaned = normalize_wikilinks(line)
        .trim()
        .trim_start_matches('#')
        .trim_start_matches('>')
        .trim()
        .to_string();
    let max_chars = 140usize;
    if cleaned.chars().count() <= max_chars {
        cleaned
    } else {
        let truncated: String = cleaned.chars().take(max_chars).collect();
        format!("{truncated}…")
    }
}

/// Detects if the cursor at `cursor_byte_offset` is currently typing inside an unclosed `[[...` link.
pub fn detect_open_wikilink_query(
    full_doc: &str,
    cursor_byte_offset: usize,
) -> Option<OpenWikiLinkQuery> {
    if cursor_byte_offset == 0
        || cursor_byte_offset > full_doc.len()
        || !full_doc.is_char_boundary(cursor_byte_offset)
    {
        return None;
    }

    // Skip YAML frontmatter
    let (raw_fm, body) = split_frontmatter(full_doc);
    if raw_fm.is_some() {
        let fm_end = full_doc.len().saturating_sub(body.len());
        if cursor_byte_offset <= fm_end {
            return None;
        }
    } else if full_doc.starts_with("---\n") || full_doc.starts_with("---\r\n") {
        return None;
    }

    let prefix = &full_doc[..cursor_byte_offset];
    let line_start_byte = prefix.rfind('\n').map(|idx| idx + 1).unwrap_or(0);
    let line_before_cursor = &prefix[line_start_byte..];

    let open_rel_byte = line_before_cursor.rfind("[[")?;
    let after_open = &line_before_cursor[open_rel_byte + 2..];

    // If `]]` already closed before the cursor, we're not inside an open WikiLink!
    if after_open.contains("]]") || after_open.contains('[') {
        return None;
    }
    // If user already typed `|` to write a custom alias, stop completing the target name.
    if after_open.contains('|') {
        return None;
    }

    let open_abs_byte = line_start_byte + open_rel_byte;
    let open_char_offset = full_doc[..open_abs_byte].chars().count();
    let cursor_char_offset = prefix.chars().count();

    Some(OpenWikiLinkQuery {
        open_char_offset,
        cursor_char_offset,
        query: after_open.to_string(),
    })
}

/// Finds the `WikiLinkOccurrence` spanning `char_offset` (used for mouse Hover Preview and Ctrl+Click).
pub fn wikilink_at_char_offset(
    raw_markdown: &str,
    char_offset: usize,
) -> Option<WikiLinkOccurrence> {
    let extracted = extract_links_and_tags(raw_markdown);
    extracted
        .wikilinks
        .into_iter()
        .find(|link| char_offset >= link.char_range.0 && char_offset < link.char_range.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_wikilinks_with_aliases_and_tags_outside_frontmatter() {
        let md = "\
---
title: Uji Tautan
tags: [meta]
---

# Bab Satu #bukan_heading_tapi_tag

[[Arya Wijaya|Arya]] melangkah ke [[Pelabuhan Kabut]] membawa `#bukan-tag` dan #misteri-utara.
";
        let res = extract_links_and_tags(md);
        assert_eq!(res.wikilinks.len(), 2);
        assert_eq!(res.wikilinks[0].target, "Arya Wijaya");
        assert_eq!(res.wikilinks[0].target_norm, "arya-wijaya");
        assert_eq!(res.wikilinks[0].alias.as_deref(), Some("Arya"));
        assert_eq!(res.wikilinks[1].target, "Pelabuhan Kabut");
        assert_eq!(res.wikilinks[1].alias, None);

        let tag_names: Vec<&str> = res.tags.iter().map(|t| t.tag.as_str()).collect();
        assert_eq!(tag_names, vec!["bukan_heading_tapi_tag", "misteri-utara"]);
    }

    #[test]
    fn detects_open_wikilink_autocomplete_prefix() {
        let doc = "Arya membuka pintu [[Pelab";
        let detected = detect_open_wikilink_query(doc, doc.len()).expect("open query");
        assert_eq!(detected.query, "Pelab");
        assert_eq!(detected.open_char_offset, 19);
        assert_eq!(detected.cursor_char_offset, 26);

        let closed = "Arya membuka pintu [[Pelabuhan Kabut]] lalu";
        assert!(detect_open_wikilink_query(closed, closed.len()).is_none());
    }
}
