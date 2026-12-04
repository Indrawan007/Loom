use crate::frontmatter::split_frontmatter;

/// Markdown formatting commands triggered by keyboard shortcuts in the prose editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatCommand {
    /// `Ctrl+B` — `**teks**`
    Bold,
    /// `Ctrl+I` — `*teks*`
    Italic,
    /// `Ctrl+U` — `<u>teks</u>`
    Underline,
    /// `Ctrl+Shift+X` — `~~teks~~`
    Strikethrough,
    /// `Ctrl+E` / `` Ctrl+` `` — `` `teks` ``
    InlineCode,
    /// `Ctrl+L` — `[[teks]]`
    WikiLink,
    /// `Ctrl+1..3` (`1..=3`) or `Ctrl+0` (`0` = plain paragraph)
    Heading(u8),
    /// `Ctrl+Shift+Q` / `Ctrl+>` — `> `
    BlockQuote,
    /// `Ctrl+Shift+8` — `- `
    BulletList,
    /// `Ctrl+Shift+7` — `1. `
    NumberedList,
    /// `Ctrl+Shift+Minus` — `*  *  *`
    SceneBreak,
}

/// Atomic character-offset replacement + resulting selection/caret range for `GtkTextBuffer`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextEdit {
    pub replace_start_char: usize,
    pub replace_end_char: usize,
    pub replacement: String,
    pub new_sel_start_char: usize,
    pub new_sel_end_char: usize,
}

/// Computes a reversible, UTF-8-safe Markdown formatting edit at `[sel_start_char..sel_end_char]`.
pub fn apply_format_command(
    full_text: &str,
    sel_start_char: usize,
    sel_end_char: usize,
    cmd: FormatCommand,
) -> Option<TextEdit> {
    let chars: Vec<char> = full_text.chars().collect();
    let len = chars.len();
    let a = sel_start_char.min(sel_end_char).min(len);
    let b = sel_start_char.max(sel_end_char).min(len);

    // Prevent formatting shortcuts from corrupting YAML frontmatter lines at the top of a file.
    let (raw_fm, body) = split_frontmatter(full_text);
    let body_start_char = if raw_fm.is_some() {
        full_text[..full_text.len().saturating_sub(body.len())]
            .chars()
            .count()
    } else {
        0
    };
    if b < body_start_char || (a < body_start_char && a == b) {
        return None;
    }
    let a = a.max(body_start_char);

    match cmd {
        FormatCommand::Bold => toggle_inline_wrap(&chars, a, b, "**", "**"),
        FormatCommand::Italic => toggle_inline_wrap(&chars, a, b, "*", "*"),
        FormatCommand::Underline => toggle_inline_wrap(&chars, a, b, "<u>", "</u>"),
        FormatCommand::Strikethrough => toggle_inline_wrap(&chars, a, b, "~~", "~~"),
        FormatCommand::InlineCode => toggle_inline_wrap(&chars, a, b, "`", "`"),
        FormatCommand::WikiLink => toggle_inline_wrap(&chars, a, b, "[[", "]]"),
        FormatCommand::Heading(level) => toggle_heading_lines(&chars, body_start_char, a, b, level),
        FormatCommand::BlockQuote => toggle_blockquote_lines(&chars, body_start_char, a, b),
        FormatCommand::BulletList => toggle_bullet_list_lines(&chars, body_start_char, a, b),
        FormatCommand::NumberedList => toggle_numbered_list_lines(&chars, body_start_char, a, b),
        FormatCommand::SceneBreak => Some(insert_scene_break(&chars, body_start_char, a, b)),
    }
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn count_stars_before(chars: &[char], idx: usize) -> usize {
    let mut n = 0;
    while idx > n && chars[idx - 1 - n] == '*' {
        n += 1;
    }
    n
}

fn count_stars_after(chars: &[char], idx: usize) -> usize {
    let mut n = 0;
    while idx + n < chars.len() && chars[idx + n] == '*' {
        n += 1;
    }
    n
}

/// Checks whether `chars[a..b]` is immediately surrounded outside by `prefix` and `suffix`,
/// handling `*` vs `**` vs `***` accurately so Bold and Italic compose cleanly.
fn has_outer_wrap(chars: &[char], a: usize, b: usize, p: &[char], s: &[char]) -> bool {
    if p == ['*'] && s == ['*'] {
        let left = count_stars_before(chars, a);
        let right = count_stars_after(chars, b);
        return left.min(right) % 2 == 1;
    }
    if p == ['*', '*'] && s == ['*', '*'] {
        let left = count_stars_before(chars, a);
        let right = count_stars_after(chars, b);
        return left.min(right) >= 2;
    }
    a >= p.len()
        && b + s.len() <= chars.len()
        && chars[a - p.len()..a] == *p
        && chars[b..b + s.len()] == *s
}

/// Checks whether `chars[a..b]` itself begins with `prefix` and ends with `suffix`.
fn has_inner_wrap(chars: &[char], a: usize, b: usize, p: &[char], s: &[char]) -> bool {
    if b < a + p.len() + s.len() {
        return false;
    }
    let sub = &chars[a..b];
    if p == ['*'] && s == ['*'] {
        let lead = sub.iter().take_while(|&&c| c == '*').count();
        let trail = sub.iter().rev().take_while(|&&c| c == '*').count();
        return sub.len() > 2 && lead.min(trail) % 2 == 1;
    }
    if p == ['*', '*'] && s == ['*', '*'] {
        let lead = sub.iter().take_while(|&&c| c == '*').count();
        let trail = sub.iter().rev().take_while(|&&c| c == '*').count();
        return sub.len() >= 4 && lead.min(trail) >= 2;
    }
    sub.starts_with(p) && sub.ends_with(s)
}

fn toggle_inline_wrap(
    chars: &[char],
    a: usize,
    b: usize,
    prefix: &str,
    suffix: &str,
) -> Option<TextEdit> {
    let p: Vec<char> = prefix.chars().collect();
    let s: Vec<char> = suffix.chars().collect();
    let plen = p.len();
    let slen = s.len();

    // Case A: Non-empty selection `[a..b]`
    if a < b {
        // 1. Selection itself includes the delimiters (e.g. user selected `**kata**`) -> unwrap
        if has_inner_wrap(chars, a, b, &p, &s) {
            let inner: String = chars[a + plen..b - slen].iter().collect();
            let inner_len = inner.chars().count();
            return Some(TextEdit {
                replace_start_char: a,
                replace_end_char: b,
                replacement: inner,
                new_sel_start_char: a,
                new_sel_end_char: a + inner_len,
            });
        }

        // 2. Delimiters sit immediately outside the selection -> unwrap
        if has_outer_wrap(chars, a, b, &p, &s) {
            let inner: String = chars[a..b].iter().collect();
            let inner_len = b - a;
            let new_start = a - plen;
            return Some(TextEdit {
                replace_start_char: a - plen,
                replace_end_char: b + slen,
                replacement: inner,
                new_sel_start_char: new_start,
                new_sel_end_char: new_start + inner_len,
            });
        }

        // 3. Wrap `[a..b]` with `prefix` + `inner` + `suffix` and keep `inner` selected
        let selected: String = chars[a..b].iter().collect();
        let replacement = format!("{prefix}{selected}{suffix}");
        return Some(TextEdit {
            replace_start_char: a,
            replace_end_char: b,
            replacement,
            new_sel_start_char: a + plen,
            new_sel_end_char: b + plen,
        });
    }

    // Case B: Caret only (`pos == a == b`)
    let pos = a;

    // 1. Caret sits inside empty markers (`**|**`, `<u>|</u>`, `[[|]]`) -> remove empty markers
    if has_outer_wrap(chars, pos, pos, &p, &s) {
        return Some(TextEdit {
            replace_start_char: pos - plen,
            replace_end_char: pos + slen,
            replacement: String::new(),
            new_sel_start_char: pos - plen,
            new_sel_end_char: pos - plen,
        });
    }

    // 2. Caret touches or sits inside a word -> toggle wrap on that word while preserving caret!
    let mut w_start = pos;
    while w_start > 0 && is_word_char(chars[w_start - 1]) {
        w_start -= 1;
    }
    let mut w_end = pos;
    while w_end < chars.len() && is_word_char(chars[w_end]) {
        w_end += 1;
    }

    if w_start < w_end {
        let word: String = chars[w_start..w_end].iter().collect();
        if has_outer_wrap(chars, w_start, w_end, &p, &s) {
            let new_caret = pos - plen;
            return Some(TextEdit {
                replace_start_char: w_start - plen,
                replace_end_char: w_end + slen,
                replacement: word,
                new_sel_start_char: new_caret,
                new_sel_end_char: new_caret,
            });
        } else {
            let replacement = format!("{prefix}{word}{suffix}");
            let new_caret = pos + plen;
            return Some(TextEdit {
                replace_start_char: w_start,
                replace_end_char: w_end,
                replacement,
                new_sel_start_char: new_caret,
                new_sel_end_char: new_caret,
            });
        }
    }

    // 3. Caret is at whitespace / empty line -> insert `prefix + suffix` and place caret inside!
    let replacement = format!("{prefix}{suffix}");
    Some(TextEdit {
        replace_start_char: pos,
        replace_end_char: pos,
        replacement,
        new_sel_start_char: pos + plen,
        new_sel_end_char: pos + plen,
    })
}

fn line_bounds_spanning(
    chars: &[char],
    min_start: usize,
    a: usize,
    b: usize,
) -> (usize, usize, String) {
    let mut start = a;
    while start > min_start && chars[start - 1] != '\n' {
        start -= 1;
    }
    // If selection ends right at line start (`b > a && chars[b - 1] == '\n'`), exclude trailing empty line.
    let effective_b = if b > a && chars[b - 1] == '\n' {
        b - 1
    } else {
        b
    };
    let mut end = effective_b;
    while end < chars.len() && chars[end] != '\n' {
        end += 1;
    }
    let block: String = chars[start..end].iter().collect();
    (start, end, block)
}

fn strip_heading_prefix(line: &str) -> (u8, &str) {
    let hashes = line.bytes().take_while(|&b| b == b'#').count();
    if (1..=6).contains(&hashes) {
        let rest = &line[hashes..];
        if rest.is_empty() {
            return (hashes as u8, "");
        }
        if let Some(stripped) = rest.strip_prefix(' ') {
            return (hashes as u8, stripped.trim_start_matches(' '));
        }
    }
    (0, line)
}

fn toggle_heading_lines(
    chars: &[char],
    min_start: usize,
    a: usize,
    b: usize,
    target_level: u8,
) -> Option<TextEdit> {
    let (line_start, line_end, block) = line_bounds_spanning(chars, min_start, a, b);
    let lines: Vec<&str> = block.split('\n').collect();

    let all_already_target = target_level > 0
        && lines
            .iter()
            .filter(|l| !l.trim().is_empty())
            .all(|l| strip_heading_prefix(l).0 == target_level);

    // Special case: single empty line and `target_level > 0` -> insert `# ` and place cursor after space
    if lines.len() == 1 && lines[0].trim().is_empty() && target_level > 0 {
        let prefix = format!("{} ", "#".repeat(target_level as usize));
        let new_pos = line_start + prefix.chars().count();
        return Some(TextEdit {
            replace_start_char: line_start,
            replace_end_char: line_end,
            replacement: prefix,
            new_sel_start_char: new_pos,
            new_sel_end_char: new_pos,
        });
    }

    let effective_level = if all_already_target { 0 } else { target_level };
    let new_lines: Vec<String> = lines
        .iter()
        .map(|l| {
            if l.trim().is_empty() {
                return (*l).to_string();
            }
            let (_, clean) = strip_heading_prefix(l);
            if effective_level == 0 {
                clean.to_string()
            } else {
                format!("{} {}", "#".repeat(effective_level as usize), clean)
            }
        })
        .collect();

    let replacement = new_lines.join("\n");
    let new_end = line_start + replacement.chars().count();
    let (sel_s, sel_e) = if a == b {
        (new_end, new_end)
    } else {
        (line_start, new_end)
    };

    Some(TextEdit {
        replace_start_char: line_start,
        replace_end_char: line_end,
        replacement,
        new_sel_start_char: sel_s,
        new_sel_end_char: sel_e,
    })
}

fn toggle_blockquote_lines(
    chars: &[char],
    min_start: usize,
    a: usize,
    b: usize,
) -> Option<TextEdit> {
    let (line_start, line_end, block) = line_bounds_spanning(chars, min_start, a, b);
    let lines: Vec<&str> = block.split('\n').collect();

    if lines.len() == 1 && lines[0].trim().is_empty() {
        let new_pos = line_start + 2;
        return Some(TextEdit {
            replace_start_char: line_start,
            replace_end_char: line_end,
            replacement: "> ".to_string(),
            new_sel_start_char: new_pos,
            new_sel_end_char: new_pos,
        });
    }

    let non_empty: Vec<&&str> = lines.iter().filter(|l| !l.trim().is_empty()).collect();
    let all_quoted = !non_empty.is_empty()
        && non_empty
            .iter()
            .all(|l| l.trim_start().starts_with('>'));

    let new_lines: Vec<String> = lines
        .iter()
        .map(|l| {
            if l.trim().is_empty() {
                return (*l).to_string();
            }
            if all_quoted {
                let trimmed = l.trim_start();
                let rest = trimmed.strip_prefix("> ").or_else(|| trimmed.strip_prefix('>')).unwrap_or(trimmed);
                rest.to_string()
            } else {
                format!("> {l}")
            }
        })
        .collect();

    let replacement = new_lines.join("\n");
    let new_end = line_start + replacement.chars().count();
    let (sel_s, sel_e) = if a == b {
        (new_end, new_end)
    } else {
        (line_start, new_end)
    };

    Some(TextEdit {
        replace_start_char: line_start,
        replace_end_char: line_end,
        replacement,
        new_sel_start_char: sel_s,
        new_sel_end_char: sel_e,
    })
}

fn strip_list_marker(line: &str) -> &str {
    let trimmed = line.trim_start_matches(' ');
    if let Some(rest) = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* ")) {
        return rest;
    }
    let digits = trimmed.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digits > 0 {
        if let Some(rest) = trimmed[digits..].strip_prefix(". ") {
            return rest;
        }
    }
    line
}

fn toggle_bullet_list_lines(
    chars: &[char],
    min_start: usize,
    a: usize,
    b: usize,
) -> Option<TextEdit> {
    let (line_start, line_end, block) = line_bounds_spanning(chars, min_start, a, b);
    let lines: Vec<&str> = block.split('\n').collect();

    if lines.len() == 1 && lines[0].trim().is_empty() {
        let new_pos = line_start + 2;
        return Some(TextEdit {
            replace_start_char: line_start,
            replace_end_char: line_end,
            replacement: "- ".to_string(),
            new_sel_start_char: new_pos,
            new_sel_end_char: new_pos,
        });
    }

    let non_empty: Vec<&&str> = lines.iter().filter(|l| !l.trim().is_empty()).collect();
    let all_bulleted = !non_empty.is_empty()
        && non_empty.iter().all(|l| {
            let t = l.trim_start_matches(' ');
            t.starts_with("- ") || t.starts_with("* ")
        });

    let new_lines: Vec<String> = lines
        .iter()
        .map(|l| {
            if l.trim().is_empty() {
                return (*l).to_string();
            }
            let clean = strip_list_marker(l);
            if all_bulleted {
                clean.to_string()
            } else {
                format!("- {clean}")
            }
        })
        .collect();

    let replacement = new_lines.join("\n");
    let new_end = line_start + replacement.chars().count();
    let (sel_s, sel_e) = if a == b {
        (new_end, new_end)
    } else {
        (line_start, new_end)
    };

    Some(TextEdit {
        replace_start_char: line_start,
        replace_end_char: line_end,
        replacement,
        new_sel_start_char: sel_s,
        new_sel_end_char: sel_e,
    })
}

fn is_numbered_line(line: &str) -> bool {
    let t = line.trim_start_matches(' ');
    let digits = t.bytes().take_while(|b| b.is_ascii_digit()).count();
    digits > 0 && t[digits..].starts_with(". ")
}

fn toggle_numbered_list_lines(
    chars: &[char],
    min_start: usize,
    a: usize,
    b: usize,
) -> Option<TextEdit> {
    let (line_start, line_end, block) = line_bounds_spanning(chars, min_start, a, b);
    let lines: Vec<&str> = block.split('\n').collect();

    if lines.len() == 1 && lines[0].trim().is_empty() {
        let new_pos = line_start + 3;
        return Some(TextEdit {
            replace_start_char: line_start,
            replace_end_char: line_end,
            replacement: "1. ".to_string(),
            new_sel_start_char: new_pos,
            new_sel_end_char: new_pos,
        });
    }

    let non_empty: Vec<&&str> = lines.iter().filter(|l| !l.trim().is_empty()).collect();
    let all_numbered = !non_empty.is_empty() && non_empty.iter().all(|l| is_numbered_line(l));

    let mut num = 1usize;
    let new_lines: Vec<String> = lines
        .iter()
        .map(|l| {
            if l.trim().is_empty() {
                return (*l).to_string();
            }
            let clean = strip_list_marker(l);
            if all_numbered {
                clean.to_string()
            } else {
                let s = format!("{num}. {clean}");
                num += 1;
                s
            }
        })
        .collect();

    let replacement = new_lines.join("\n");
    let new_end = line_start + replacement.chars().count();
    let (sel_s, sel_e) = if a == b {
        (new_end, new_end)
    } else {
        (line_start, new_end)
    };

    Some(TextEdit {
        replace_start_char: line_start,
        replace_end_char: line_end,
        replacement,
        new_sel_start_char: sel_s,
        new_sel_end_char: sel_e,
    })
}

fn insert_scene_break(chars: &[char], min_start: usize, a: usize, b: usize) -> TextEdit {
    let at_line_start = a == min_start || chars[a - 1] == '\n';
    let prev_blank = a >= min_start + 2 && chars[a - 1] == '\n' && chars[a - 2] == '\n';

    let lead = if prev_blank || a == min_start {
        ""
    } else if at_line_start {
        "\n"
    } else {
        "\n\n"
    };
    let replacement = format!("{lead}*  *  *\n\n");
    let new_pos = a + replacement.chars().count();
    TextEdit {
        replace_start_char: a,
        replace_end_char: b,
        replacement,
        new_sel_start_char: new_pos,
        new_sel_end_char: new_pos,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply_str(doc: &str, a: usize, b: usize, cmd: FormatCommand) -> (String, usize, usize) {
        let edit = apply_format_command(doc, a, b, cmd).expect("edit");
        let mut chars: Vec<char> = doc.chars().collect();
        let rep_chars: Vec<char> = edit.replacement.chars().collect();
        chars.splice(edit.replace_start_char..edit.replace_end_char, rep_chars);
        (
            chars.into_iter().collect(),
            edit.new_sel_start_char,
            edit.new_sel_end_char,
        )
    }

    #[test]
    fn bold_and_italic_compose_and_unwrap_reversibly() {
        let doc = "Ia berbisik pelan.";
        // Select "berbisik" (chars 3..11)
        let (d1, s1, e1) = apply_str(doc, 3, 11, FormatCommand::Bold);
        assert_eq!(d1, "Ia **berbisik** pelan.");
        assert_eq!((s1, e1), (5, 13));

        // Add Italic on top of Bold -> `***berbisik***`
        let (d2, s2, e2) = apply_str(&d1, s1, e1, FormatCommand::Italic);
        assert_eq!(d2, "Ia ***berbisik*** pelan.");
        assert_eq!((s2, e2), (6, 14));

        // Remove Bold while keeping Italic -> `*berbisik*`
        let (d3, s3, e3) = apply_str(&d2, s2, e2, FormatCommand::Bold);
        assert_eq!(d3, "Ia *berbisik* pelan.");
        assert_eq!((s3, e3), (4, 12));

        // Remove Italic -> back to plain `berbisik`
        let (d4, s4, e4) = apply_str(&d3, s3, e3, FormatCommand::Italic);
        assert_eq!(d4, "Ia berbisik pelan.");
        assert_eq!((s4, e4), (3, 11));
    }

    #[test]
    fn underline_strikethrough_code_and_wikilink_toggle_cleanly() {
        let doc = "Kapten Arya";
        // Underline "Arya" (7..11)
        let (u1, s1, e1) = apply_str(doc, 7, 11, FormatCommand::Underline);
        assert_eq!(u1, "Kapten <u>Arya</u>");
        let (u2, _, _) = apply_str(&u1, s1, e1, FormatCommand::Underline);
        assert_eq!(u2, "Kapten Arya");

        // Caret inside word `Ar|ya` (offset 9) toggles WikiLink on whole word
        let (w1, ws, we) = apply_str(doc, 9, 9, FormatCommand::WikiLink);
        assert_eq!(w1, "Kapten [[Arya]]");
        assert_eq!(ws, we);
        let (w2, _, _) = apply_str(&w1, ws, we, FormatCommand::WikiLink);
        assert_eq!(w2, "Kapten Arya");

        // Caret at end after space inserts empty `****` with cursor inside `**|**`
        let (b1, bs, _) = apply_str("Kata ", 5, 5, FormatCommand::Bold);
        assert_eq!(b1, "Kata ****");
        assert_eq!(bs, 7);
        let (b2, bs2, _) = apply_str(&b1, bs, bs, FormatCommand::Bold);
        assert_eq!(b2, "Kata ");
        assert_eq!(bs2, 5);
    }

    #[test]
    fn heading_blockquote_and_list_toggles_work() {
        let (h1, s, _) = apply_str("Bab Satu", 3, 3, FormatCommand::Heading(2));
        assert_eq!(h1, "## Bab Satu");
        let (h2, _, _) = apply_str(&h1, s, s, FormatCommand::Heading(2));
        assert_eq!(h2, "Bab Satu");

        let (q1, qs, _) = apply_str("Kutipan tua", 2, 2, FormatCommand::BlockQuote);
        assert_eq!(q1, "> Kutipan tua");
        let (q2, _, _) = apply_str(&q1, qs, qs, FormatCommand::BlockQuote);
        assert_eq!(q2, "Kutipan tua");

        let (l1, ls, le) = apply_str("Satu\nDua", 0, 8, FormatCommand::NumberedList);
        assert_eq!(l1, "1. Satu\n2. Dua");
        let (l2, _, _) = apply_str(&l1, ls, le, FormatCommand::BulletList);
        assert_eq!(l2, "- Satu\n- Dua");
    }
}
