use crate::frontmatter::split_frontmatter;

/// Describes an inline character replacement right before the cursor position (in `char` units).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TypographyReplacement {
    /// Number of Unicode scalar values (`char`s) immediately before the cursor to replace.
    pub delete_chars_before_cursor: usize,
    /// Replacement text to insert in their place.
    pub replacement: &'static str,
}

/// Evaluates whether the most recently typed character at `cursor_byte_offset` in `full_doc`
/// should trigger a Smart Typography conversion (`—`, `…`, `“...”`, `‘...’`).
///
/// Only triggers when `inserted_text` is a single punctuation trigger (`"-"`, `"."`, `"\""`, `"'"`),
/// so pasting multi-character blocks from the clipboard is never unexpectedly mutated.
pub fn evaluate_smart_typography(
    full_doc: &str,
    cursor_byte_offset: usize,
    inserted_text: &str,
) -> Option<TypographyReplacement> {
    if !matches!(inserted_text, "-" | "." | "\"" | "'") {
        return None;
    }
    if cursor_byte_offset == 0 || cursor_byte_offset > full_doc.len() {
        return None;
    }
    if !full_doc.is_char_boundary(cursor_byte_offset) {
        return None;
    }

    // 1. Never alter characters inside YAML Frontmatter (or an unclosed opening `---` block).
    if is_inside_frontmatter_region(full_doc, cursor_byte_offset) {
        return None;
    }

    let prefix = &full_doc[..cursor_byte_offset];

    // 2. Never alter characters inside fenced code blocks or inline backtick spans.
    if is_inside_code_context(prefix) {
        return None;
    }

    let current_line = prefix.rsplit('\n').next().unwrap_or(prefix);

    match inserted_text {
        "-" => {
            // If the user typed `-` right after `—` at the very start of a line (`—-`),
            // restore `---` so YAML frontmatter / Markdown horizontal rules stay effortless!
            if current_line == "—-" {
                return Some(TypographyReplacement {
                    delete_chars_before_cursor: 2,
                    replacement: "---",
                });
            }
            // Don't convert HTML comments `<!--` or existing `---` sequences.
            if current_line.ends_with("---") || current_line.ends_with("<!--") {
                return None;
            }
            if current_line.ends_with("--") {
                return Some(TypographyReplacement {
                    delete_chars_before_cursor: 2,
                    replacement: "—",
                });
            }
            None
        }

        "." => {
            if current_line.ends_with("...") && !current_line.ends_with("....") {
                return Some(TypographyReplacement {
                    delete_chars_before_cursor: 3,
                    replacement: "…",
                });
            }
            None
        }

        "\"" => {
            let prev_char = current_line
                .strip_suffix('"')
                .and_then(|before| before.chars().last());
            let replacement = if is_opening_quote_context(prev_char) {
                "“"
            } else {
                "”"
            };
            Some(TypographyReplacement {
                delete_chars_before_cursor: 1,
                replacement,
            })
        }

        "'" => {
            let prev_char = current_line
                .strip_suffix('\'')
                .and_then(|before| before.chars().last());
            let replacement = if is_opening_quote_context(prev_char) {
                "‘"
            } else {
                "’"
            };
            Some(TypographyReplacement {
                delete_chars_before_cursor: 1,
                replacement,
            })
        }

        _ => None,
    }
}

fn is_opening_quote_context(prev: Option<char>) -> bool {
    match prev {
        None => true,
        Some(ch) => {
            ch.is_whitespace()
                || matches!(ch, '(' | '[' | '{' | '—' | '–' | '-' | '“' | '‘' | '>' | '*')
        }
    }
}

fn is_inside_frontmatter_region(full_doc: &str, cursor_byte_offset: usize) -> bool {
    let (raw_fm, body) = split_frontmatter(full_doc);
    if raw_fm.is_some() {
        let fm_end_byte = full_doc.len().saturating_sub(body.len());
        if cursor_byte_offset <= fm_end_byte {
            return true;
        }
    } else if full_doc.starts_with("---\n") || full_doc.starts_with("---\r\n") || full_doc == "---"
    {
        // Unclosed YAML frontmatter at top of file while user is typing it.
        return true;
    }
    false
}

fn is_inside_code_context(prefix: &str) -> bool {
    let mut in_fence = false;
    let mut last_fence_end = 0usize;
    let mut byte_pos = 0usize;

    for line in prefix.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            last_fence_end = byte_pos + line.len();
        }
        byte_pos += line.len();
    }

    if in_fence {
        return true;
    }

    let current_line = prefix[last_fence_end..]
        .rsplit('\n')
        .next()
        .unwrap_or(&prefix[last_fence_end..]);
    let backticks = current_line.chars().filter(|&c| c == '`').count();
    backticks % 2 == 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_em_dash_and_restores_horizontal_rule_on_third_hyphen() {
        let s1 = "Ia berhenti--";
        assert_eq!(
            evaluate_smart_typography(s1, s1.len(), "-"),
            Some(TypographyReplacement {
                delete_chars_before_cursor: 2,
                replacement: "—",
            })
        );

        // Typing a 3rd `-` at the start of a line after `—` restores `---`.
        let s2 = "\n—-";
        assert_eq!(
            evaluate_smart_typography(s2, s2.len(), "-"),
            Some(TypographyReplacement {
                delete_chars_before_cursor: 2,
                replacement: "---",
            })
        );
    }

    #[test]
    fn converts_ellipsis_and_curly_quotes_contextually() {
        let s_ell = "Tunggu sebentar...";
        assert_eq!(
            evaluate_smart_typography(s_ell, s_ell.len(), "."),
            Some(TypographyReplacement {
                delete_chars_before_cursor: 3,
                replacement: "…",
            })
        );

        let open_q = "\"";
        assert_eq!(
            evaluate_smart_typography(open_q, open_q.len(), "\""),
            Some(TypographyReplacement {
                delete_chars_before_cursor: 1,
                replacement: "“",
            })
        );

        let close_q = "“Kita berangkat sekarang,\"";
        assert_eq!(
            evaluate_smart_typography(close_q, close_q.len(), "\""),
            Some(TypographyReplacement {
                delete_chars_before_cursor: 1,
                replacement: "”",
            })
        );
    }

    #[test]
    fn skips_frontmatter_and_inline_code() {
        let fm = "---\ntitle: \"Kapal--\"";
        assert_eq!(evaluate_smart_typography(fm, fm.len(), "\""), None);

        let code = "Gunakan perintah `--help`";
        // Inside inline backtick before closing backtick:
        let open_code = "Gunakan `--";
        assert_eq!(
            evaluate_smart_typography(open_code, open_code.len(), "-"),
            None
        );
    }
}
