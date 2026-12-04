use std::io::Cursor;
use std::path::{Path, PathBuf};

use docx_rs::{
    AlignmentType, Docx, Footer, Header, LineSpacing, PageMargin, PageNum, Paragraph, Run,
    RunFonts, SpecialIndentType,
};
use epub_builder::{EpubBuilder, EpubContent, EpubVersion, ReferenceType, ZipLibrary};
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use crate::error::{LoomError, Result};
use crate::frontmatter::split_frontmatter;
use crate::pdf_export::{export_book_to_pdf, write_binary_atomic};
use crate::stats::TextStats;
use crate::storage::{read_text_file, write_atomic};
use crate::vault::{Vault, VaultSection};

/// Target publication format supported by Loom's Manuscript Compiler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompileFormat {
    Epub,
    Pdf,
    Docx,
    Markdown,
    TypstSource,
}

impl CompileFormat {
    pub const ALL: [CompileFormat; 5] = [
        Self::Epub,
        Self::Pdf,
        Self::Docx,
        Self::Markdown,
        Self::TypstSource,
    ];

    pub fn extension(self) -> &'static str {
        match self {
            Self::Epub => "epub",
            Self::Pdf => "pdf",
            Self::Docx => "docx",
            Self::Markdown => "md",
            Self::TypstSource => "typ",
        }
    }

    pub fn from_index(idx: u32) -> Self {
        match idx {
            0 => Self::Epub,
            1 => Self::Pdf,
            2 => Self::Docx,
            3 => Self::Markdown,
            _ => Self::TypstSource,
        }
    }
}

/// Book typography & layout preset for compilation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CompilePreset {
    #[default]
    TradePaperback,
    IndonesianNovelA5,
    StandardManuscript,
}

impl CompilePreset {
    pub fn from_index(idx: u32) -> Self {
        match idx {
            1 => Self::IndonesianNovelA5,
            2 => Self::StandardManuscript,
            _ => Self::TradePaperback,
        }
    }
}

/// User-configurable options for Manuscript Compilation.
#[derive(Debug, Clone)]
pub struct CompileOptions {
    pub title: String,
    pub subtitle: String,
    pub author: String,
    pub language: String,
    pub preset: CompilePreset,
    pub dinkus: String,
    pub include_title_page: bool,
    pub include_toc: bool,
    pub auto_number_chapters: bool,
    pub strip_hashtags: bool,
}

impl CompileOptions {
    pub fn from_vault(vault: &Vault) -> Self {
        Self {
            title: vault.config.book.title.clone(),
            subtitle: vault.config.book.subtitle.clone(),
            author: vault.config.book.author.clone(),
            language: if vault.config.book.language.trim().is_empty() {
                "id".to_string()
            } else {
                vault.config.book.language.clone()
            },
            preset: CompilePreset::TradePaperback,
            dinkus: "*  *  *".to_string(),
            include_title_page: true,
            include_toc: true,
            auto_number_chapters: true,
            strip_hashtags: true,
        }
    }

    pub fn effective_dinkus(&self) -> String {
        let trimmed = self.dinkus.trim();
        if trimmed.is_empty() {
            if self.preset == CompilePreset::StandardManuscript {
                "#".to_string()
            } else {
                "*  *  *".to_string()
            }
        } else {
            trimmed.to_string()
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineRun {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub code: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompiledBlock {
    Heading { level: u8, text: String },
    Paragraph { runs: Vec<InlineRun> },
    BlockQuote { runs: Vec<InlineRun> },
    CodeBlock(String),
    SceneBreak,
}

#[derive(Debug, Clone)]
pub struct CompiledScene {
    pub title: String,
    pub blocks: Vec<CompiledBlock>,
    pub clean_markdown: String,
    pub words: usize,
}

#[derive(Debug, Clone)]
pub struct CompiledChapter {
    pub raw_group: String,
    pub title: String,
    pub scenes: Vec<CompiledScene>,
    pub words: usize,
}

#[derive(Debug, Clone)]
pub struct CompiledBook {
    pub options: CompileOptions,
    pub chapters: Vec<CompiledChapter>,
    pub total_scenes: usize,
    pub total_words: usize,
}

#[derive(Debug, Clone)]
pub struct CompileSummary {
    pub output_path: PathBuf,
    pub format: CompileFormat,
    pub chapter_count: usize,
    pub scene_count: usize,
    pub word_count: usize,
}

/// Compiles all `Manuscript` scenes in Binder order into a structured `CompiledBook`.
///
/// Automatically strips YAML Frontmatter (preventing private `notes` from leaking),
/// resolves `[[WikiLinks]]` / `[[Target|Alias]]` into clean prose, and optionally removes `#tags`.
pub fn compile_vault(vault: &Vault, options: &CompileOptions) -> Result<CompiledBook> {
    let mut chapters: Vec<CompiledChapter> = Vec::new();
    let mut total_scenes = 0usize;
    let mut total_words = 0usize;

    for entry in vault
        .entries
        .iter()
        .filter(|e| e.section == VaultSection::Manuscript)
    {
        let raw = read_text_file(&entry.path)?;
        let clean_md = sanitize_manuscript_prose(&raw, &entry.display_title, options.strip_hashtags);
        let stats = TextStats::compute(&clean_md);
        let blocks = parse_markdown_blocks(&clean_md);

        let scene = CompiledScene {
            title: entry.display_title.clone(),
            blocks,
            clean_markdown: clean_md,
            words: stats.words,
        };

        total_scenes += 1;
        total_words += scene.words;

        if let Some(last) = chapters.last_mut().filter(|c| c.raw_group == entry.group) {
            last.words += scene.words;
            last.scenes.push(scene);
        } else {
            chapters.push(CompiledChapter {
                raw_group: entry.group.clone(),
                title: vault.config.binder.chapter_titles.get(&entry.group)
                    .cloned().unwrap_or_else(|| humanize_chapter_folder(&entry.group)),
                words: scene.words,
                scenes: vec![scene],
            });
        }
    }

    Ok(CompiledBook {
        options: options.clone(),
        chapters,
        total_scenes,
        total_words,
    })
}

/// Compiles `vault` and exports it directly to `output_path` in the requested `format`.
pub fn compile_and_export(
    vault: &Vault,
    options: &CompileOptions,
    format: CompileFormat,
    output_path: &Path,
) -> Result<CompileSummary> {
    let book = compile_vault(vault, options)?;
    export_compiled_book(&book, format, output_path)
}

/// Exports an already-compiled `CompiledBook` to `output_path`.
pub fn export_compiled_book(
    book: &CompiledBook,
    format: CompileFormat,
    output_path: &Path,
) -> Result<CompileSummary> {
    match format {
        CompileFormat::Markdown => {
            let md = render_compiled_markdown(book);
            write_atomic(output_path, &md)?;
        }
        CompileFormat::TypstSource => {
            let typ = render_typst_source(book);
            write_atomic(output_path, &typ)?;
        }
        CompileFormat::Pdf => {
            let typ = render_typst_source(book);
            export_book_to_pdf(book, &typ, output_path)?;
        }
        CompileFormat::Epub => {
            export_book_to_epub(book, output_path)?;
        }
        CompileFormat::Docx => {
            export_book_to_docx(book, output_path)?;
        }
    }

    Ok(CompileSummary {
        output_path: output_path.to_path_buf(),
        format,
        chapter_count: book.chapters.len(),
        scene_count: book.total_scenes,
        word_count: book.total_words,
    })
}

/// Formats chapter title with optional automatic chapter numbering.
pub fn chapter_heading_label(options: &CompileOptions, chapter_idx: usize, clean_title: &str) -> String {
    let num = chapter_idx + 1;
    if !options.auto_number_chapters {
        return clean_title.to_string();
    }
    let is_en = options.language.trim().to_ascii_lowercase().starts_with("en");
    let prefix = if is_en {
        format!("Chapter {num}")
    } else {
        format!("Bab {num}")
    };

    if clean_title.is_empty()
        || clean_title.eq_ignore_ascii_case(&prefix)
        || clean_title.eq_ignore_ascii_case(&format!("bab {num:02}"))
        || clean_title.eq_ignore_ascii_case(&format!("chapter {num:02}"))
    {
        prefix
    } else {
        format!("{prefix} — {clean_title}")
    }
}

/// Converts folder slugs like `"Bab-01-Kabut-di-Pelabuhan"` into `"Kabut di Pelabuhan"`.
pub fn humanize_chapter_folder(raw_group: &str) -> String {
    let trimmed = raw_group.trim();
    let lower = trimmed.to_ascii_lowercase();

    let rest = if let Some(s) = lower.strip_prefix("bab-") {
        &trimmed[trimmed.len() - s.len()..]
    } else if let Some(s) = lower.strip_prefix("bab_") {
        &trimmed[trimmed.len() - s.len()..]
    } else if let Some(s) = lower.strip_prefix("chapter-") {
        &trimmed[trimmed.len() - s.len()..]
    } else if let Some(s) = lower.strip_prefix("chapter_") {
        &trimmed[trimmed.len() - s.len()..]
    } else {
        trimmed
    };

    let without_digits = rest
        .trim_start_matches(|c: char| c.is_ascii_digit())
        .trim_start_matches(['-', '_', ' ']);

    if without_digits.is_empty() {
        return trimmed.replace(['-', '_'], " ");
    }

    without_digits.replace(['-', '_'], " ")
}

/// Strips YAML Frontmatter, resolves `[[WikiLinks]]` / `[[Target|Alias]]` into clean prose,
/// removes redundant leading `# Scene Title`, and optionally strips inline `#tags`.
pub fn sanitize_manuscript_prose(raw_markdown: &str, scene_title: &str, strip_hashtags: bool) -> String {
    let (_fm, body) = split_frontmatter(raw_markdown);

    let mut out_lines: Vec<String> = Vec::new();
    let mut in_fence = false;
    let mut skipped_leading_h1 = false;
    let mut saw_nonempty = false;

    for line in body.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            out_lines.push(line.to_string());
            saw_nonempty = true;
            continue;
        }

        if in_fence {
            out_lines.push(line.to_string());
            continue;
        }

        // Strip leading `# Scene Title` if it duplicates the scene's own title so scenes
        // merge seamlessly within compiled chapters.
        if !saw_nonempty && !skipped_leading_h1 {
            if trimmed.is_empty() {
                continue;
            }
            if let Some(h1_rest) = trimmed.strip_prefix("# ") {
                let cleaned_h1 = replace_wikilinks_in_line(h1_rest.trim());
                if normalize_title_cmp(&cleaned_h1) == normalize_title_cmp(scene_title) {
                    skipped_leading_h1 = true;
                    continue;
                }
            }
        }

        saw_nonempty = saw_nonempty || !trimmed.is_empty();
        let no_links = replace_wikilinks_in_line(line);
        let final_line = if strip_hashtags {
            strip_inline_hashtags(&no_links)
        } else {
            no_links
        };
        out_lines.push(final_line);
    }

    out_lines.join("\n").trim().to_string()
}

fn normalize_title_cmp(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Replaces `[[Target|Alias]]` -> `Alias` and `[[Target#Section]]` -> `Target` outside inline code.
pub fn replace_wikilinks_in_line(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let bytes = line.as_bytes();
    let mut i = 0usize;
    let mut in_code = false;

    while i < bytes.len() {
        if bytes[i] == b'`' {
            in_code = !in_code;
            out.push('`');
            i += 1;
            continue;
        }

        if !in_code && i + 1 < bytes.len() && bytes[i] == b'[' && bytes[i + 1] == b'[' {
            let content_start = i + 2;
            if let Some(rel_close) = line[content_start..].find("]]") {
                let inner = &line[content_start..content_start + rel_close];
                if !inner.is_empty() && !inner.contains('\n') && !inner.contains('[') {
                    let rendered = if let Some((_target, alias)) = inner.split_once('|') {
                        let clean_alias = alias.trim();
                        if clean_alias.is_empty() {
                            inner.split('#').next().unwrap_or(inner).trim()
                        } else {
                            clean_alias
                        }
                    } else {
                        inner.split('#').next().unwrap_or(inner).trim()
                    };
                    out.push_str(rendered);
                    i = content_start + rel_close + 2;
                    continue;
                }
            }
        }

        let ch = line[i..].chars().next().expect("valid utf8");
        out.push(ch);
        i += ch.len_utf8();
    }

    out
}

/// Removes inline `#tag` markers while preserving Markdown `# Headings`, inline code, and clean spacing.
fn strip_inline_hashtags(line: &str) -> String {
    let trimmed_start = line.trim_start();
    if trimmed_start.starts_with('#') {
        let hashes = trimmed_start.chars().take_while(|&c| c == '#').count();
        if (1..=6).contains(&hashes) && trimmed_start[hashes..].starts_with(' ') {
            // Preserve heading prefix, strip any trailing hashtags inside heading text.
            let prefix_len = line.len() - trimmed_start.len() + hashes + 1;
            let (prefix, rest) = line.split_at(prefix_len);
            return format!("{prefix}{}", strip_hashtags_from_segment(rest));
        }
    }
    strip_hashtags_from_segment(line)
}

fn strip_hashtags_from_segment(segment: &str) -> String {
    let mut out = String::with_capacity(segment.len());
    let chars: Vec<char> = segment.chars().collect();
    let mut i = 0usize;
    let mut in_code = false;

    while i < chars.len() {
        let c = chars[i];
        if c == '`' {
            in_code = !in_code;
            out.push(c);
            i += 1;
            continue;
        }

        if !in_code && c == '#' {
            let prev_ok = i == 0 || chars[i - 1].is_whitespace() || matches!(chars[i - 1], '(' | '[' | '"' | '“');
            if prev_ok && i + 1 < chars.len() && chars[i + 1].is_alphabetic() {
                let mut end = i + 1;
                while end < chars.len()
                    && (chars[end].is_alphanumeric() || matches!(chars[end], '_' | '-' | '/'))
                {
                    end += 1;
                }
                // Trim single preceding space if followed immediately by punctuation or EOL
                let next_is_punct_or_end = end >= chars.len()
                    || matches!(chars[end], '.' | ',' | ';' | ':' | '!' | '?' | ')' | ']' | '"' | '”');
                if next_is_punct_or_end && out.ends_with(' ') && !out.ends_with("  ") {
                    out.pop();
                }
                i = end;
                continue;
            }
        }

        out.push(c);
        i += 1;
    }

    out.trim_end().to_string()
}

fn parse_markdown_blocks(clean_md: &str) -> Vec<CompiledBlock> {
    let parser = Parser::new_ext(clean_md, Options::ENABLE_STRIKETHROUGH);
    let mut blocks = Vec::new();

    let mut in_heading: Option<u8> = None;
    let mut heading_text = String::new();

    let mut in_paragraph = false;
    let mut in_blockquote = false;
    let mut in_codeblock = false;
    let mut codeblock_buf = String::new();

    let mut bold = 0u32;
    let mut italic = 0u32;
    let mut underline = 0u32;
    let mut strike = 0u32;
    let mut current_runs: Vec<InlineRun> = Vec::new();

    for event in parser {
        match event {
            Event::Start(tag) => match tag {
                Tag::Heading { level, .. } => {
                    let lvl = match level {
                        HeadingLevel::H1 => 1,
                        HeadingLevel::H2 => 2,
                        HeadingLevel::H3 => 3,
                        _ => 4,
                    };
                    in_heading = Some(lvl);
                    heading_text.clear();
                }
                Tag::BlockQuote(_) => {
                    in_blockquote = true;
                    current_runs.clear();
                }
                Tag::Paragraph => {
                    in_paragraph = true;
                    if !in_blockquote {
                        current_runs.clear();
                    } else if !current_runs.is_empty() {
                        push_run(
                            &mut current_runs,
                            " ",
                            (bold > 0, italic > 0, underline > 0, strike > 0, false),
                        );
                    }
                }
                Tag::CodeBlock(_) => {
                    in_codeblock = true;
                    codeblock_buf.clear();
                }
                Tag::Strong => bold += 1,
                Tag::Emphasis => italic += 1,
                Tag::Strikethrough => strike += 1,
                _ => {}
            },
            Event::End(tag_end) => match tag_end {
                TagEnd::Heading(_) => {
                    if let Some(level) = in_heading.take() {
                        let clean = heading_text.trim().to_string();
                        if !clean.is_empty() {
                            blocks.push(CompiledBlock::Heading { level, text: clean });
                        }
                    }
                }
                TagEnd::Paragraph => {
                    in_paragraph = false;
                    underline = 0;
                    if !in_blockquote && !current_runs.is_empty() {
                        blocks.push(CompiledBlock::Paragraph {
                            runs: std::mem::take(&mut current_runs),
                        });
                    }
                }
                TagEnd::BlockQuote(_) => {
                    in_blockquote = false;
                    underline = 0;
                    if !current_runs.is_empty() {
                        blocks.push(CompiledBlock::BlockQuote {
                            runs: std::mem::take(&mut current_runs),
                        });
                    }
                }
                TagEnd::CodeBlock => {
                    in_codeblock = false;
                    blocks.push(CompiledBlock::CodeBlock(
                        codeblock_buf.trim_end_matches('\n').to_string(),
                    ));
                    codeblock_buf.clear();
                }
                TagEnd::Strong => bold = bold.saturating_sub(1),
                TagEnd::Emphasis => italic = italic.saturating_sub(1),
                TagEnd::Strikethrough => strike = strike.saturating_sub(1),
                _ => {}
            },
            Event::InlineHtml(html) => {
                if html.eq_ignore_ascii_case("<u>") {
                    underline += 1;
                } else if html.eq_ignore_ascii_case("</u>") {
                    underline = underline.saturating_sub(1);
                }
            }
            Event::Text(text) => {
                if in_heading.is_some() {
                    heading_text.push_str(&text);
                } else if in_codeblock {
                    codeblock_buf.push_str(&text);
                } else if in_paragraph || in_blockquote {
                    push_run(
                        &mut current_runs,
                        &text,
                        (bold > 0, italic > 0, underline > 0, strike > 0, false),
                    );
                }
            }
            Event::Code(code) => {
                if in_heading.is_some() {
                    heading_text.push_str(&code);
                } else if in_paragraph || in_blockquote {
                    push_run(
                        &mut current_runs,
                        &code,
                        (bold > 0, italic > 0, underline > 0, strike > 0, true),
                    );
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if in_heading.is_some() {
                    heading_text.push(' ');
                } else if in_paragraph || in_blockquote {
                    push_run(
                        &mut current_runs,
                        " ",
                        (bold > 0, italic > 0, underline > 0, strike > 0, false),
                    );
                }
            }
            Event::Rule => {
                blocks.push(CompiledBlock::SceneBreak);
            }
            _ => {}
        }
    }

    blocks
}

fn push_run(
    runs: &mut Vec<InlineRun>,
    text: &str,
    styles: (bool, bool, bool, bool, bool),
) {
    let (bold, italic, underline, strike, code) = styles;
    if text.is_empty() {
        return;
    }
    if let Some(last) = runs.last_mut() {
        if last.bold == bold
            && last.italic == italic
            && last.underline == underline
            && last.strike == strike
            && last.code == code
        {
            last.text.push_str(text);
            return;
        }
    }
    runs.push(InlineRun {
        text: text.to_string(),
        bold,
        italic,
        underline,
        strike,
        code,
    });
}

/// Renders the compiled manuscript as a single clean `.md` file.
pub fn render_compiled_markdown(book: &CompiledBook) -> String {
    let mut out = String::new();

    if book.options.include_title_page {
        out.push_str(&format!("# {}\n\n", book.options.title.trim()));
        if !book.options.subtitle.trim().is_empty() {
            out.push_str(&format!("*{}*\n\n", book.options.subtitle.trim()));
        }
        if !book.options.author.trim().is_empty() {
            let by = if book.options.language.starts_with("en") {
                "By"
            } else {
                "Oleh"
            };
            out.push_str(&format!("**{by} {}**\n\n", book.options.author.trim()));
        }
        out.push_str("---\n\n");
    }

    if book.options.include_toc && !book.chapters.is_empty() {
        let toc_heading = if book.options.language.starts_with("en") {
            "## Contents"
        } else {
            "## Daftar Isi"
        };
        out.push_str(toc_heading);
        out.push_str("\n\n");
        for (idx, ch) in book.chapters.iter().enumerate() {
            let label = chapter_heading_label(&book.options, idx, &ch.title);
            out.push_str(&format!("{}. {}\n", idx + 1, label));
        }
        out.push_str("\n---\n\n");
    }

    let dinkus = book.options.effective_dinkus();
    for (ch_idx, ch) in book.chapters.iter().enumerate() {
        if ch_idx > 0 {
            out.push_str("\n\n");
        }
        let heading = chapter_heading_label(&book.options, ch_idx, &ch.title);
        out.push_str(&format!("## {heading}\n\n"));

        for (s_idx, scene) in ch.scenes.iter().enumerate() {
            if s_idx > 0 {
                out.push_str(&format!("\n\n{dinkus}\n\n"));
            }
            let replaced_rules = scene
                .clean_markdown
                .lines()
                .map(|l| {
                    let t = l.trim();
                    if matches!(t, "***" | "---" | "* * *" | "___") {
                        dinkus.as_str()
                    } else {
                        l
                    }
                })
                .collect::<Vec<_>>()
                .join("\n");
            out.push_str(replaced_rules.trim());
        }
        out.push('\n');
    }

    out
}

/// Renders a print-ready Typst (`.typ`) book layout source file.
pub fn render_typst_source(book: &CompiledBook) -> String {
    let mut typ = String::new();
    let (paper_spec, font_list, size_pt, leading_em, indent_pt) = match book.options.preset {
        CompilePreset::TradePaperback => (
            "width: 5.5in, height: 8.5in, margin: (top: 0.75in, bottom: 0.75in, inside: 0.8in, outside: 0.65in)",
            "(\"Literata\", \"Noto Serif\", \"Liberation Serif\", \"DejaVu Serif\")",
            "10.5pt",
            "0.68em",
            "1.4em",
        ),
        CompilePreset::IndonesianNovelA5 => (
            "paper: \"a5\", margin: (top: 2cm, bottom: 2cm, inside: 2.2cm, outside: 1.8cm)",
            "(\"Literata\", \"Noto Serif\", \"Liberation Serif\", \"DejaVu Serif\")",
            "10.5pt",
            "0.72em",
            "1.4em",
        ),
        CompilePreset::StandardManuscript => (
            "paper: \"us-letter\", margin: 1in",
            "(\"Courier New\", \"Liberation Mono\", \"DejaVu Sans Mono\")",
            "12pt",
            "1.35em",
            "0.5in",
        ),
    };

    let lang_code = if book.options.language.starts_with("en") {
        "en"
    } else {
        "id"
    };

    typ.push_str(&format!(
        "// Dihasilkan oleh Loom Manuscript Compiler\n\
         #set document(title: \"{}\", author: \"{}\")\n\
         #set page({paper_spec}, numbering: \"1\")\n\
         #set text(font: {font_list}, size: {size_pt}, lang: \"{lang_code}\")\n\
         #set par(justify: true, leading: {leading_em}, first-line-indent: {indent_pt})\n\n",
        escape_typst_str(&book.options.title),
        escape_typst_str(&book.options.author),
    ));

    if book.options.include_title_page {
        typ.push_str("#page(numbering: none)[\n  #v(28%)\n  #align(center)[\n");
        typ.push_str(&format!(
            "    #text(size: 22pt, weight: \"bold\")[{}]\n",
            escape_typst_markup(&book.options.title)
        ));
        if !book.options.subtitle.trim().is_empty() {
            typ.push_str(&format!(
                "    #v(0.8em)\n    #text(size: 13pt, style: \"italic\")[{}]\n",
                escape_typst_markup(book.options.subtitle.trim())
            ));
        }
        if !book.options.author.trim().is_empty() {
            let by = if lang_code == "en" { "by" } else { "Oleh" };
            typ.push_str(&format!(
                "    #v(2.5em)\n    #text(size: 12pt)[{by} {}]\n",
                escape_typst_markup(book.options.author.trim())
            ));
        }
        typ.push_str("  ]\n]\n\n");
    }

    if book.options.include_toc && !book.chapters.is_empty() {
        let toc_title = if lang_code == "en" {
            "Contents"
        } else {
            "Daftar Isi"
        };
        typ.push_str(&format!(
            "#page(numbering: \"i\")[\n  #outline(title: \"{toc_title}\", depth: 1)\n]\n\n"
        ));
    }

    let dinkus = escape_typst_markup(&book.options.effective_dinkus());

    for (ch_idx, chapter) in book.chapters.iter().enumerate() {
        typ.push_str("#pagebreak(weak: true)\n#v(10%)\n");
        let heading = chapter_heading_label(&book.options, ch_idx, &chapter.title);
        typ.push_str(&format!(
            "= {}\n#v(1.5em)\n\n",
            escape_typst_markup(&heading)
        ));

        for (s_idx, scene) in chapter.scenes.iter().enumerate() {
            if s_idx > 0 {
                typ.push_str(&format!(
                    "\n#v(1em)\n#align(center)[{dinkus}]\n#v(1em)\n\n"
                ));
            }
            for block in &scene.blocks {
                match block {
                    CompiledBlock::Heading { level, text } => {
                        let eqs = "=".repeat((*level as usize + 1).min(4));
                        typ.push_str(&format!("{eqs} {}\n\n", escape_typst_markup(text)));
                    }
                    CompiledBlock::SceneBreak => {
                        typ.push_str(&format!(
                            "\n#v(0.8em)\n#align(center)[{dinkus}]\n#v(0.8em)\n\n"
                        ));
                    }
                    CompiledBlock::Paragraph { runs } => {
                        typ.push_str(&runs_to_typst(runs));
                        typ.push_str("\n\n");
                    }
                    CompiledBlock::BlockQuote { runs } => {
                        typ.push_str("#quote(block: true)[\n  ");
                        typ.push_str(&runs_to_typst(runs));
                        typ.push_str("\n]\n\n");
                    }
                    CompiledBlock::CodeBlock(code) => {
                        typ.push_str("```\n");
                        typ.push_str(code);
                        typ.push_str("\n```\n\n");
                    }
                }
            }
        }
    }

    typ
}

fn runs_to_typst(runs: &[InlineRun]) -> String {
    let mut s = String::new();
    for r in runs {
        if r.code {
            s.push('`');
            s.push_str(&r.text.replace('`', "\\`"));
            s.push('`');
            continue;
        }
        let escaped = escape_typst_markup(&r.text);
        let base = match (r.bold, r.italic) {
            (true, true) => format!("*_ {escaped} _*"),
            (true, false) => format!("*{escaped}*"),
            (false, true) => format!("_{escaped}_"),
            (false, false) => escaped,
        };
        if r.underline {
            s.push_str(&format!("#underline[{base}]"));
        } else {
            s.push_str(&base);
        }
    }
    s
}

fn escape_typst_str(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn escape_typst_markup(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' | '#' | '*' | '_' | '`' | '$' | '@' | '<' | '>' | '[' | ']' => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

/// Exports `CompiledBook` into a valid EPUB 3.0 eBook using `epub-builder`.
fn export_book_to_epub(book: &CompiledBook, output_path: &Path) -> Result<()> {
    let zip_lib = ZipLibrary::new().map_err(|e| LoomError::Export(e.to_string()))?;
    let mut builder = EpubBuilder::new(zip_lib).map_err(|e| LoomError::Export(e.to_string()))?;

    let lang = if book.options.language.trim().is_empty() {
        "id"
    } else {
        book.options.language.trim()
    };
    let toc_title = if lang.starts_with("en") {
        "Contents"
    } else {
        "Daftar Isi"
    };

    builder.epub_version(EpubVersion::V30);
    builder.set_title(book.options.title.trim());
    builder.set_lang(lang);
    builder.set_generator("Loom Novel Studio");
    builder.set_toc_name(toc_title);

    if !book.options.author.trim().is_empty() {
        builder.add_author(book.options.author.trim());
    }
    if !book.options.subtitle.trim().is_empty() {
        builder.add_description(book.options.subtitle.trim());
    }

    let css = r#"
body {
  font-family: "Literata", "Georgia", "Noto Serif", serif;
  line-height: 1.68;
  margin: 5% 6%;
  color: #1c1b18;
}
h1.chapter-title {
  text-align: center;
  font-size: 1.55em;
  margin-top: 2.4em;
  margin-bottom: 1.6em;
  letter-spacing: 0.03em;
}
p {
  margin: 0;
  text-indent: 1.5em;
  text-align: justify;
}
p.first-para {
  text-indent: 0;
}
p.dinkus {
  text-indent: 0;
  text-align: center;
  margin: 1.5em 0;
  letter-spacing: 0.25em;
}
blockquote {
  margin: 1.1em 1.8em;
  font-style: italic;
}
.title-page {
  text-align: center;
  margin-top: 22%;
}
.title-page h1 {
  font-size: 2.1em;
  margin-bottom: 0.4em;
}
.title-page .subtitle {
  font-style: italic;
  font-size: 1.15em;
  margin-bottom: 2em;
}
.title-page .author {
  font-size: 1.1em;
  margin-top: 2.2em;
}
"#;

    builder
        .stylesheet(css.as_bytes())
        .map_err(|e| LoomError::Export(e.to_string()))?;

    if book.options.include_title_page {
        let by = if lang.starts_with("en") { "by" } else { "Oleh" };
        let subtitle_html = if book.options.subtitle.trim().is_empty() {
            String::new()
        } else {
            format!(
                "<div class=\"subtitle\">{}</div>",
                escape_xhtml(book.options.subtitle.trim())
            )
        };
        let author_html = if book.options.author.trim().is_empty() {
            String::new()
        } else {
            format!(
                "<div class=\"author\">{} {}</div>",
                by,
                escape_xhtml(book.options.author.trim())
            )
        };
        let title_xhtml = wrap_xhtml_doc(
            &book.options.title,
            &format!(
                "<div class=\"title-page\"><h1>{}</h1>{subtitle_html}{author_html}</div>",
                escape_xhtml(&book.options.title)
            ),
        );
        builder
            .add_content(
                EpubContent::new("title_page.xhtml", title_xhtml.as_bytes())
                    .title(if lang.starts_with("en") {
                        "Title Page"
                    } else {
                        "Halaman Judul"
                    })
                    .reftype(ReferenceType::TitlePage),
            )
            .map_err(|e| LoomError::Export(e.to_string()))?;
    }

    if book.options.include_toc {
        builder.inline_toc();
    }

    let dinkus_escaped = escape_xhtml(&book.options.effective_dinkus());

    for (ch_idx, ch) in book.chapters.iter().enumerate() {
        let heading = chapter_heading_label(&book.options, ch_idx, &ch.title);
        let mut body_html = format!("<h1 class=\"chapter-title\">{}</h1>\n", escape_xhtml(&heading));

        for (s_idx, scene) in ch.scenes.iter().enumerate() {
            if s_idx > 0 {
                body_html.push_str(&format!("<p class=\"dinkus\">{dinkus_escaped}</p>\n"));
            }
            let mut is_first_para = true;
            for block in &scene.blocks {
                match block {
                    CompiledBlock::Heading { level, text } => {
                        let tag = match level {
                            1 => "h2",
                            2 => "h3",
                            _ => "h4",
                        };
                        body_html.push_str(&format!("<{tag}>{}</{tag}>\n", escape_xhtml(text)));
                        is_first_para = true;
                    }
                    CompiledBlock::SceneBreak => {
                        body_html.push_str(&format!("<p class=\"dinkus\">{dinkus_escaped}</p>\n"));
                        is_first_para = true;
                    }
                    CompiledBlock::Paragraph { runs } => {
                        let cls = if is_first_para {
                            " class=\"first-para\""
                        } else {
                            ""
                        };
                        body_html.push_str(&format!("<p{cls}>{}</p>\n", runs_to_xhtml(runs)));
                        is_first_para = false;
                    }
                    CompiledBlock::BlockQuote { runs } => {
                        body_html.push_str(&format!(
                            "<blockquote><p class=\"first-para\">{}</p></blockquote>\n",
                            runs_to_xhtml(runs)
                        ));
                        is_first_para = true;
                    }
                    CompiledBlock::CodeBlock(code) => {
                        body_html.push_str(&format!("<pre>{}</pre>\n", escape_xhtml(code)));
                        is_first_para = true;
                    }
                }
            }
        }

        let file_name = format!("chapter_{:03}.xhtml", ch_idx + 1);
        let chapter_xhtml = wrap_xhtml_doc(&heading, &body_html);
        let mut content = EpubContent::new(file_name, chapter_xhtml.as_bytes()).title(&heading);
        if ch_idx == 0 {
            content = content.reftype(ReferenceType::Text);
        }
        builder
            .add_content(content)
            .map_err(|e| LoomError::Export(e.to_string()))?;
    }

    let mut epub_bytes = Vec::new();
    builder
        .generate(&mut epub_bytes)
        .map_err(|e| LoomError::Export(e.to_string()))?;

    write_binary_atomic(output_path, &epub_bytes)
}

fn wrap_xhtml_doc(title: &str, inner_body: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE html>\n\
         <html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\">\n\
         <head>\n  \
           <meta charset=\"UTF-8\" />\n  \
           <title>{}</title>\n  \
           <link rel=\"stylesheet\" type=\"text/css\" href=\"stylesheet.css\" />\n\
         </head>\n\
         <body>\n{inner_body}</body>\n\
         </html>\n",
        escape_xhtml(title)
    )
}

fn runs_to_xhtml(runs: &[InlineRun]) -> String {
    let mut out = String::new();
    for r in runs {
        let mut piece = escape_xhtml(&r.text);
        if r.code {
            piece = format!("<code>{piece}</code>");
        }
        if r.strike {
            piece = format!("<del>{piece}</del>");
        }
        if r.underline {
            piece = format!("<u>{piece}</u>");
        }
        if r.italic {
            piece = format!("<em>{piece}</em>");
        }
        if r.bold {
            piece = format!("<strong>{piece}</strong>");
        }
        out.push_str(&piece);
    }
    out
}

fn escape_xhtml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

/// Exports `CompiledBook` into a native `.docx` file via `docx-rs`.
fn export_book_to_docx(book: &CompiledBook, output_path: &Path) -> Result<()> {
    let (page_w, page_h, margin, font_name, base_half_pt, line_twips, indent_twips) =
        match book.options.preset {
            CompilePreset::TradePaperback => (
                7_920u32,  // 5.5 in
                12_240u32, // 8.5 in
                PageMargin {
                    top: 1_080,
                    left: 1_150,
                    bottom: 1_080,
                    right: 1_080,
                    header: 540,
                    footer: 540,
                    gutter: 0,
                },
                "Georgia",
                22usize, // 11pt
                320i32,  // 1.33x spacing
                420i32,
            ),
            CompilePreset::IndonesianNovelA5 => (
                8_391u32,  // 148 mm
                11_906u32, // 210 mm
                PageMargin {
                    top: 1_134,
                    left: 1_134,
                    bottom: 1_134,
                    right: 1_134,
                    header: 560,
                    footer: 560,
                    gutter: 0,
                },
                "Georgia",
                22usize,
                330i32,
                420i32,
            ),
            CompilePreset::StandardManuscript => (
                12_240u32, // 8.5 in
                15_840u32, // 11.0 in
                PageMargin {
                    top: 1_440,
                    left: 1_440,
                    bottom: 1_440,
                    right: 1_440,
                    header: 720,
                    footer: 720,
                    gutter: 0,
                },
                "Courier New",
                24usize, // 12pt
                480i32,  // Double-spaced
                720i32,  // 0.5 inch first-line indent
            ),
        };

    let default_fonts = RunFonts::new().ascii(font_name).hi_ansi(font_name);
    let header_prefix = if book.options.author.trim().is_empty() {
        format!("{}  —  ", book.options.title.trim())
    } else {
        format!(
            "{} / {}  —  ",
            book.options.author.trim(),
            book.options.title.trim()
        )
    };

    let running_header = Header::new().add_paragraph(
        Paragraph::new()
            .align(AlignmentType::Right)
            .add_run(
                Run::new()
                    .add_text(header_prefix)
                    .size(18)
                    .italic()
                    .fonts(default_fonts.clone()),
            )
            .add_page_num(PageNum::new()),
    );

    let running_footer = Footer::new().add_paragraph(
        Paragraph::new()
            .align(AlignmentType::Center)
            .add_page_num(PageNum::new()),
    );

    let mut docx = Docx::new()
        .page_size(page_w, page_h)
        .page_margin(margin)
        .default_fonts(default_fonts.clone())
        .default_size(base_half_pt)
        .default_line_spacing(LineSpacing::new().line(line_twips))
        .title_pg()
        .header(running_header)
        .footer(running_footer);

    if book.options.include_title_page {
        for _ in 0..6 {
            docx = docx.add_paragraph(Paragraph::new());
        }
        docx = docx.add_paragraph(
            Paragraph::new().align(AlignmentType::Center).add_run(
                Run::new()
                    .add_text(book.options.title.trim())
                    .bold()
                    .size(36)
                    .fonts(default_fonts.clone()),
            ),
        );
        if !book.options.subtitle.trim().is_empty() {
            docx = docx.add_paragraph(
                Paragraph::new().align(AlignmentType::Center).add_run(
                    Run::new()
                        .add_text(book.options.subtitle.trim())
                        .italic()
                        .size(24)
                        .fonts(default_fonts.clone()),
                ),
            );
        }
        if !book.options.author.trim().is_empty() {
            let by = if book.options.language.starts_with("en") {
                format!("by {}", book.options.author.trim())
            } else {
                format!("Oleh {}", book.options.author.trim())
            };
            docx = docx
                .add_paragraph(Paragraph::new())
                .add_paragraph(
                    Paragraph::new().align(AlignmentType::Center).add_run(
                        Run::new()
                            .add_text(by)
                            .size(24)
                            .fonts(default_fonts.clone()),
                    ),
                );
        }
        let words_note = if book.options.language.starts_with("en") {
            format!("{} words", book.total_words)
        } else {
            format!("{} kata", book.total_words)
        };
        docx = docx
            .add_paragraph(Paragraph::new())
            .add_paragraph(
                Paragraph::new().align(AlignmentType::Center).add_run(
                    Run::new()
                        .add_text(words_note)
                        .size(20)
                        .italic()
                        .fonts(default_fonts.clone()),
                ),
            );
    }

    if book.options.include_toc && !book.chapters.is_empty() {
        let toc_title = if book.options.language.starts_with("en") {
            "CONTENTS"
        } else {
            "DAFTAR ISI"
        };
        docx = docx.add_paragraph(
            Paragraph::new()
                .page_break_before(book.options.include_title_page)
                .align(AlignmentType::Center)
                .add_run(
                    Run::new()
                        .add_text(toc_title)
                        .bold()
                        .size(28)
                        .fonts(default_fonts.clone()),
                ),
        );
        docx = docx.add_paragraph(Paragraph::new());
        for (idx, ch) in book.chapters.iter().enumerate() {
            let label = format!(
                "{}. {}",
                idx + 1,
                chapter_heading_label(&book.options, idx, &ch.title)
            );
            docx = docx.add_paragraph(
                Paragraph::new().add_run(
                    Run::new()
                        .add_text(label)
                        .size(base_half_pt)
                        .fonts(default_fonts.clone()),
                ),
            );
        }
    }

    let dinkus = book.options.effective_dinkus();
    let para_align = if book.options.preset == CompilePreset::StandardManuscript {
        AlignmentType::Left
    } else {
        AlignmentType::Both
    };

    for (ch_idx, chapter) in book.chapters.iter().enumerate() {
        let need_break = ch_idx > 0 || book.options.include_title_page || book.options.include_toc;
        let heading = chapter_heading_label(&book.options, ch_idx, &chapter.title);

        docx = docx.add_paragraph(
            Paragraph::new()
                .page_break_before(need_break)
                .align(AlignmentType::Center)
                .line_spacing(LineSpacing::new().before(360).after(360).line(line_twips))
                .add_run(
                    Run::new()
                        .add_text(heading)
                        .bold()
                        .size(28)
                        .fonts(default_fonts.clone()),
                ),
        );

        for (s_idx, scene) in chapter.scenes.iter().enumerate() {
            if s_idx > 0 {
                docx = docx.add_paragraph(
                    Paragraph::new()
                        .align(AlignmentType::Center)
                        .line_spacing(LineSpacing::new().before(200).after(200).line(line_twips))
                        .add_run(
                            Run::new()
                                .add_text(&dinkus)
                                .size(base_half_pt)
                                .fonts(default_fonts.clone()),
                        ),
                );
            }

            let mut is_first_para = true;
            for block in &scene.blocks {
                match block {
                    CompiledBlock::Heading { level, text } => {
                        let h_size = match level {
                            1 => base_half_pt + 6,
                            2 => base_half_pt + 4,
                            _ => base_half_pt + 2,
                        };
                        docx = docx.add_paragraph(
                            Paragraph::new()
                                .keep_next(true)
                                .line_spacing(
                                    LineSpacing::new().before(200).after(120).line(line_twips),
                                )
                                .add_run(
                                    Run::new()
                                        .add_text(text)
                                        .bold()
                                        .size(h_size)
                                        .fonts(default_fonts.clone()),
                                ),
                        );
                        is_first_para = true;
                    }
                    CompiledBlock::SceneBreak => {
                        docx = docx.add_paragraph(
                            Paragraph::new()
                                .align(AlignmentType::Center)
                                .line_spacing(
                                    LineSpacing::new().before(200).after(200).line(line_twips),
                                )
                                .add_run(
                                    Run::new()
                                        .add_text(&dinkus)
                                        .size(base_half_pt)
                                        .fonts(default_fonts.clone()),
                                ),
                        );
                        is_first_para = true;
                    }
                    CompiledBlock::Paragraph { runs } => {
                        let mut p = Paragraph::new()
                            .align(para_align)
                            .line_spacing(LineSpacing::new().line(line_twips));
                        if !is_first_para {
                            p = p.indent(
                                None,
                                Some(SpecialIndentType::FirstLine(indent_twips)),
                                None,
                                None,
                            );
                        }
                        for r in runs {
                            p = p.add_run(docx_run_from_inline(
                                r,
                                base_half_pt,
                                &default_fonts,
                                false,
                            ));
                        }
                        docx = docx.add_paragraph(p);
                        is_first_para = false;
                    }
                    CompiledBlock::BlockQuote { runs } => {
                        let mut p = Paragraph::new()
                            .indent(Some(560), None, Some(560), None)
                            .line_spacing(
                                LineSpacing::new().before(120).after(120).line(line_twips),
                            );
                        for r in runs {
                            p = p.add_run(docx_run_from_inline(
                                r,
                                base_half_pt,
                                &default_fonts,
                                true,
                            ));
                        }
                        docx = docx.add_paragraph(p);
                        is_first_para = true;
                    }
                    CompiledBlock::CodeBlock(code) => {
                        let mono_font = RunFonts::new().ascii("Courier New").hi_ansi("Courier New");
                        for line in code.lines() {
                            docx = docx.add_paragraph(
                                Paragraph::new().indent(Some(360), None, None, None).add_run(
                                    Run::new()
                                        .add_text(line)
                                        .size(base_half_pt.saturating_sub(2))
                                        .fonts(mono_font.clone()),
                                ),
                            );
                        }
                        is_first_para = true;
                    }
                }
            }
        }
    }

    let mut cursor = Cursor::new(Vec::new());
    docx.build()
        .pack(&mut cursor)
        .map_err(|e| LoomError::Export(e.to_string()))?;

    write_binary_atomic(output_path, &cursor.into_inner())
}

fn docx_run_from_inline(
    r: &InlineRun,
    base_half_pt: usize,
    default_fonts: &RunFonts,
    force_italic: bool,
) -> Run {
    let fonts = if r.code {
        RunFonts::new().ascii("Courier New").hi_ansi("Courier New")
    } else {
        default_fonts.clone()
    };
    let mut run = Run::new().add_text(&r.text).size(base_half_pt).fonts(fonts);
    if r.bold {
        run = run.bold();
    }
    if r.italic || force_italic {
        run = run.italic();
    }
    if r.underline {
        run = run.underline("single");
    }
    if r.strike {
        run = run.strike();
    }
    run
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::write_atomic;

    #[test]
    fn native_pdf_rejects_unsupported_unicode_instead_of_corrupting_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = Vault::init_new(dir.path(), "Unicode").unwrap();
        let scene = vault.create_scene(Some("Bab-01"), "Cerita").unwrap();
        std::fs::write(scene, "Cerita 漢字").unwrap();
        vault.reload().unwrap();
        let options = CompileOptions::from_vault(&vault);
        let book = compile_vault(&vault, &options).unwrap();
        let err = crate::pdf_export::render_native_pdf_bytes(&book).unwrap_err();
        assert!(err.to_string().contains("Typst"));
    }

    #[test]
    fn cleans_wikilinks_aliases_hashtags_and_author_notes() {
        let raw = "---\ntitle: Kapal Terakhir\nnotes: Rahasia penulis jangan diekspor!\n---\n\n# Kapal Terakhir\n\n[[Arya Wijaya|Arya]] tiba di [[Pelabuhan Kabut#Dermaga Tujuh]] membawa [[Kompas Abu]] #artefak.\n";
        let cleaned = sanitize_manuscript_prose(raw, "Kapal Terakhir", true);
        assert_eq!(
            cleaned,
            "Arya tiba di Pelabuhan Kabut membawa Kompas Abu."
        );
        assert!(!cleaned.contains("Rahasia penulis"));
    }

    #[test]
    fn compiles_and_exports_all_formats_end_to_end() {
        let dir = tempfile::tempdir().expect("tempdir");
        let vault_dir = dir.path().join("novel");
        let mut vault = Vault::init_new(&vault_dir, "Lautan Kabut Utara").expect("init vault");
        vault.config.book.author = "Nadia Pratama".to_string();
        vault.config.book.subtitle = "Kronik Perairan Es".to_string();
        vault.config.save(&vault.root).expect("save config");

        let s2 = vault
            .create_scene(Some("Bab-01"), "Lentera Merah")
            .expect("scene 2");
        write_atomic(
            &s2,
            "---\ntitle: Lentera Merah\nnotes: Catatan internal editor\n---\n\n# Lentera Merah\n\n[[Tokoh Utama|Sang Kapten]] menyalakan lentera di tepi dermaga #pembuka.\n\n***\n\nKabut menebal *perlahan*.\n",
        )
        .expect("write s2");
        vault.reload().expect("reload");

        let opts = CompileOptions::from_vault(&vault);
        let out_dir = dir.path().join("exports");

        for fmt in CompileFormat::ALL {
            let target = out_dir.join(format!("buku.{}", fmt.extension()));
            let summary = compile_and_export(&vault, &opts, fmt, &target).expect("export format");
            assert!(target.is_file());
            let metadata = std::fs::metadata(&target).expect("stat");
            assert!(metadata.len() > 40);
            assert_eq!(summary.chapter_count, 1);
            assert_eq!(summary.scene_count, 2);
        }

        // Verify PDF magic header and Markdown cleanliness
        let pdf_bytes = std::fs::read(out_dir.join("buku.pdf")).expect("read pdf");
        assert!(pdf_bytes.starts_with(b"%PDF-1.7"));

        let md_text = std::fs::read_to_string(out_dir.join("buku.md")).expect("read md");
        assert!(md_text.contains("Sang Kapten menyalakan lentera di tepi dermaga."));
        assert!(!md_text.contains("Catatan internal editor"));
        assert!(!md_text.contains("[["));
    }
}
