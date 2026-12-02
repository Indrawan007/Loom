use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::Command;

use crate::compiler::{
    chapter_heading_label, CompilePreset, CompiledBlock, CompiledBook, InlineRun,
};
use crate::error::{LoomError, Result};
use crate::storage::write_atomic;

/// Exports a compiled book to `.pdf`.
///
/// Strategy:
/// 1. Renders a print-ready Typst document (`.typ`) and invokes `typst compile` if the `typst`
///    binary is available on `PATH` (delivering full HarfBuzz/system-font typesetting).
/// 2. Automatically falls back to Loom's built-in pure-Rust PDF 1.7 book typesetter so one-click
///    PDF export works out of the box on any Linux system without external dependencies.
pub fn export_book_to_pdf(book: &CompiledBook, typst_source: &str, output_path: &Path) -> Result<()> {
    if let Some(parent) = output_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|source| LoomError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
    }

    if try_compile_with_typst_cli(typst_source, output_path).unwrap_or(false) {
        return Ok(());
    }

    let pdf_bytes = render_native_pdf_bytes(book)?;
    write_binary_atomic(output_path, &pdf_bytes)
}

fn try_compile_with_typst_cli(typst_source: &str, output_path: &Path) -> Option<bool> {
    let probe = Command::new("typst").arg("--version").output().ok()?;
    if !probe.status.success() {
        return Some(false);
    }

    let parent = output_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let stamp = ulid::Ulid::new().to_string();
    let temp_typ = parent.join(format!(".loom-compile-{stamp}.typ"));
    let temp_pdf = parent.join(format!(".loom-compile-{stamp}.pdf"));

    if write_atomic(&temp_typ, typst_source).is_err() {
        return Some(false);
    }

    let status = Command::new("typst")
        .arg("compile")
        .arg(&temp_typ)
        .arg(&temp_pdf)
        .status();
    let _ = fs::remove_file(&temp_typ);

    match status {
        Ok(st) if st.success() && temp_pdf.is_file() && fs::rename(&temp_pdf, output_path).is_ok() => {
            Some(true)
        }
        _ => {
            let _ = fs::remove_file(&temp_pdf);
            Some(false)
        }
    }
}

pub(crate) fn write_binary_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|source| LoomError::Io {
        path: parent.to_path_buf(),
        source,
    })?;

    let tmp_path = parent.join(format!(".loom-tmp-{}.bin", ulid::Ulid::new()));
    {
        let mut file = fs::File::create(&tmp_path).map_err(|source| LoomError::Io {
            path: tmp_path.clone(),
            source,
        })?;
        file.write_all(bytes).map_err(|source| LoomError::Io {
            path: tmp_path.clone(),
            source,
        })?;
        file.sync_all().map_err(|source| LoomError::Io {
            path: tmp_path.clone(),
            source,
        })?;
    }

    fs::rename(&tmp_path, path).map_err(|source| {
        let _ = fs::remove_file(&tmp_path);
        LoomError::Io {
            path: path.to_path_buf(),
            source,
        }
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FontSlot {
    Regular,
    Bold,
    Italic,
    BoldItalic,
}

impl FontSlot {
    fn pdf_name(self) -> &'static str {
        match self {
            Self::Regular => "/F1",
            Self::Bold => "/F2",
            Self::Italic => "/F3",
            Self::BoldItalic => "/F4",
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct PdfLayoutSpec {
    page_w: f32,
    page_h: f32,
    margin_top: f32,
    margin_bottom: f32,
    margin_side: f32,
    font_size: f32,
    line_height: f32,
    first_line_indent: f32,
    monospace: bool,
}

impl PdfLayoutSpec {
    fn from_preset(preset: CompilePreset) -> Self {
        match preset {
            CompilePreset::TradePaperback => Self {
                page_w: 396.0, // 5.5 in
                page_h: 612.0, // 8.5 in
                margin_top: 54.0,
                margin_bottom: 54.0,
                margin_side: 50.0,
                font_size: 10.5,
                line_height: 15.2,
                first_line_indent: 16.0,
                monospace: false,
            },
            CompilePreset::IndonesianNovelA5 => Self {
                page_w: 419.5, // 148 mm
                page_h: 595.3, // 210 mm
                margin_top: 52.0,
                margin_bottom: 52.0,
                margin_side: 52.0,
                font_size: 10.5,
                line_height: 15.5,
                first_line_indent: 16.0,
                monospace: false,
            },
            CompilePreset::StandardManuscript => Self {
                page_w: 612.0, // 8.5 in
                page_h: 792.0, // 11.0 in
                margin_top: 72.0,
                margin_bottom: 72.0,
                margin_side: 72.0,
                font_size: 12.0,
                line_height: 24.0, // Double-spaced
                first_line_indent: 36.0,
                monospace: true,
            },
        }
    }

    fn text_width(&self) -> f32 {
        self.page_w - 2.0 * self.margin_side
    }
}

#[derive(Debug, Clone)]
struct StyledWord {
    text: String,
    slot: FontSlot,
}

#[derive(Debug, Clone)]
struct PdfDrawOp {
    x: f32,
    y: f32,
    size: f32,
    slot: FontSlot,
    text: String,
}

#[derive(Debug, Clone, Default)]
struct PdfPage {
    ops: Vec<PdfDrawOp>,
    suppress_chrome: bool,
}

/// Renders a complete multi-page PDF 1.7 book directly in pure Rust.
pub fn render_native_pdf_bytes(book: &CompiledBook) -> Result<Vec<u8>> {
    let spec = PdfLayoutSpec::from_preset(book.options.preset);

    // First pass: paginate body chapters to compute exact 1-based page numbers for the TOC.
    let (body_pages_pass1, chapter_rel_pages) = paginate_chapters(book, &spec);

    let title_pages = if book.options.include_title_page {
        vec![build_title_page(book, &spec)]
    } else {
        Vec::new()
    };

    let toc_pages_est = if book.options.include_toc && !book.chapters.is_empty() {
        build_toc_pages(book, &spec, &chapter_rel_pages, title_pages.len() + 1)
    } else {
        Vec::new()
    };

    let body_start_page_1based = title_pages.len() + toc_pages_est.len() + 1;
    let toc_pages = if book.options.include_toc && !book.chapters.is_empty() {
        build_toc_pages(book, &spec, &chapter_rel_pages, body_start_page_1based)
    } else {
        Vec::new()
    };

    let final_body_start = title_pages.len() + toc_pages.len() + 1;
    let _ = final_body_start;

    let mut all_pages = Vec::new();
    all_pages.extend(title_pages);
    all_pages.extend(toc_pages);
    all_pages.extend(body_pages_pass1);

    if all_pages.is_empty() {
        all_pages.push(PdfPage {
            ops: Vec::new(),
            suppress_chrome: true,
        });
    }

    // Add running header & centered page numbers on non-title pages.
    let total_pages = all_pages.len();
    for (idx, page) in all_pages.iter_mut().enumerate() {
        let page_num = idx + 1;
        if page.suppress_chrome {
            continue;
        }
        let header_y = spec.page_h - (spec.margin_top * 0.55);
        let footer_y = spec.margin_bottom * 0.52;

        let running_header = if spec.monospace && !book.options.author.trim().is_empty() {
            format!(
                "{} / {} / {}",
                book.options.author.trim(),
                book.options.title.trim(),
                page_num
            )
        } else {
            book.options.title.trim().to_string()
        };

        if !running_header.is_empty() {
            let hdr_size = (spec.font_size - 2.0).max(8.0);
            let hdr_w = measure_text(&running_header, hdr_size, FontSlot::Italic, spec.monospace);
            let hdr_x = if spec.monospace {
                (spec.page_w - spec.margin_side - hdr_w).max(spec.margin_side)
            } else {
                ((spec.page_w - hdr_w) * 0.5).max(spec.margin_side)
            };
            page.ops.push(PdfDrawOp {
                x: hdr_x,
                y: header_y,
                size: hdr_size,
                slot: FontSlot::Italic,
                text: running_header,
            });
        }

        if !spec.monospace {
            let pg_str = format!("{page_num}");
            let _ = total_pages;
            let pg_size = (spec.font_size - 1.5).max(8.5);
            let pg_w = measure_text(&pg_str, pg_size, FontSlot::Regular, spec.monospace);
            page.ops.push(PdfDrawOp {
                x: ((spec.page_w - pg_w) * 0.5).max(spec.margin_side),
                y: footer_y,
                size: pg_size,
                slot: FontSlot::Regular,
                text: pg_str,
            });
        }
    }

    // The built-in PDF fonts only support WinAnsi; refuse to silently corrupt prose.
    for ch in all_pages.iter().flat_map(|page| page.ops.iter()).flat_map(|op| op.text.chars()) {
        if !matches!(ch, '\n' | '\r' | '\t' | '€' | '…' | '‘' | '’' | '“' | '”' | '•' | '✦' | '❦' | '–' | '—')
            && !((' '..='~').contains(&ch) || ('\u{00a0}'..='\u{00ff}').contains(&ch)) {
            return Err(crate::error::LoomError::Export(format!(
                "The built-in PDF renderer does not support ‘{ch}’. Install Typst for Unicode export."
            )));
        }
    }
    Ok(encode_pdf_document(&all_pages, &spec))
}

fn build_title_page(book: &CompiledBook, spec: &PdfLayoutSpec) -> PdfPage {
    let mut ops = Vec::new();

    if spec.monospace {
        // Standard Manuscript upper-right word count header
        let approx_words = ((book.total_words + 50) / 100) * 100;
        let wc_label = if book.options.language.starts_with("en") {
            format!("Approx. {} words", approx_words.max(book.total_words))
        } else {
            format!("Sekitar {} kata", approx_words.max(book.total_words))
        };
        let w = measure_text(&wc_label, spec.font_size, FontSlot::Regular, true);
        ops.push(PdfDrawOp {
            x: (spec.page_w - spec.margin_side - w).max(spec.margin_side),
            y: spec.page_h - spec.margin_top,
            size: spec.font_size,
            slot: FontSlot::Regular,
            text: wc_label,
        });
        if !book.options.author.trim().is_empty() {
            ops.push(PdfDrawOp {
                x: spec.margin_side,
                y: spec.page_h - spec.margin_top,
                size: spec.font_size,
                slot: FontSlot::Regular,
                text: book.options.author.trim().to_string(),
            });
        }
    }

    let title_size = if spec.monospace { 14.0 } else { 20.0 };
    let mut y = spec.page_h * 0.60;

    for line in wrap_plain_lines(&book.options.title, spec.text_width(), title_size, FontSlot::Bold, spec.monospace) {
        let lw = measure_text(&line, title_size, FontSlot::Bold, spec.monospace);
        ops.push(PdfDrawOp {
            x: ((spec.page_w - lw) * 0.5).max(spec.margin_side),
            y,
            size: title_size,
            slot: FontSlot::Bold,
            text: line,
        });
        y -= title_size * 1.35;
    }

    if !book.options.subtitle.trim().is_empty() {
        y -= 8.0;
        let sub_size = (spec.font_size + 1.5).min(14.0);
        for line in wrap_plain_lines(
            book.options.subtitle.trim(),
            spec.text_width(),
            sub_size,
            FontSlot::Italic,
            spec.monospace,
        ) {
            let lw = measure_text(&line, sub_size, FontSlot::Italic, spec.monospace);
            ops.push(PdfDrawOp {
                x: ((spec.page_w - lw) * 0.5).max(spec.margin_side),
                y,
                size: sub_size,
                slot: FontSlot::Italic,
                text: line,
            });
            y -= sub_size * 1.35;
        }
    }

    if !book.options.author.trim().is_empty() {
        y -= 28.0;
        let by_prefix = if book.options.language.starts_with("en") {
            format!("by {}", book.options.author.trim())
        } else {
            format!("Oleh {}", book.options.author.trim())
        };
        let auth_size = spec.font_size + 1.0;
        let lw = measure_text(&by_prefix, auth_size, FontSlot::Regular, spec.monospace);
        ops.push(PdfDrawOp {
            x: ((spec.page_w - lw) * 0.5).max(spec.margin_side),
            y,
            size: auth_size,
            slot: FontSlot::Regular,
            text: by_prefix,
        });
    }

    PdfPage {
        ops,
        suppress_chrome: true,
    }
}

fn build_toc_pages(
    book: &CompiledBook,
    spec: &PdfLayoutSpec,
    chapter_rel_pages: &[usize],
    body_start_page_1based: usize,
) -> Vec<PdfPage> {
    let mut pages = Vec::new();
    let mut cur = PdfPage {
        ops: Vec::new(),
        suppress_chrome: true,
    };
    let mut y = spec.page_h - spec.margin_top - 24.0;

    let heading = if book.options.language.starts_with("en") {
        "CONTENTS"
    } else {
        "DAFTAR ISI"
    };
    let h_size = spec.font_size + 3.5;
    let hw = measure_text(heading, h_size, FontSlot::Bold, spec.monospace);
    cur.ops.push(PdfDrawOp {
        x: ((spec.page_w - hw) * 0.5).max(spec.margin_side),
        y,
        size: h_size,
        slot: FontSlot::Bold,
        text: heading.to_string(),
    });
    y -= spec.line_height * 2.0;

    for (idx, ch) in book.chapters.iter().enumerate() {
        if y < spec.margin_bottom + spec.line_height {
            pages.push(cur);
            cur = PdfPage {
                ops: Vec::new(),
                suppress_chrome: true,
            };
            y = spec.page_h - spec.margin_top;
        }

        let label = chapter_heading_label(&book.options, idx, &ch.title);
        let page_no = body_start_page_1based + chapter_rel_pages.get(idx).copied().unwrap_or(0);
        let pg_str = page_no.to_string();

        cur.ops.push(PdfDrawOp {
            x: spec.margin_side,
            y,
            size: spec.font_size,
            slot: FontSlot::Regular,
            text: label,
        });

        let pw = measure_text(&pg_str, spec.font_size, FontSlot::Regular, spec.monospace);
        cur.ops.push(PdfDrawOp {
            x: (spec.page_w - spec.margin_side - pw).max(spec.margin_side),
            y,
            size: spec.font_size,
            slot: FontSlot::Regular,
            text: pg_str,
        });

        y -= spec.line_height * 1.25;
    }

    pages.push(cur);
    pages
}

fn paginate_chapters(book: &CompiledBook, spec: &PdfLayoutSpec) -> (Vec<PdfPage>, Vec<usize>) {
    let mut pages: Vec<PdfPage> = Vec::new();
    let mut chapter_rel_pages = Vec::with_capacity(book.chapters.len());

    for (ch_idx, chapter) in book.chapters.iter().enumerate() {
        chapter_rel_pages.push(pages.len());
        let mut cur = PdfPage::default();
        let mut y = spec.page_h - spec.margin_top - 36.0;

        // Chapter heading
        let ch_heading = chapter_heading_label(&book.options, ch_idx, &chapter.title);
        let ch_size = if spec.monospace { 12.0 } else { 15.0 };
        for line in wrap_plain_lines(&ch_heading, spec.text_width(), ch_size, FontSlot::Bold, spec.monospace) {
            let lw = measure_text(&line, ch_size, FontSlot::Bold, spec.monospace);
            cur.ops.push(PdfDrawOp {
                x: ((spec.page_w - lw) * 0.5).max(spec.margin_side),
                y,
                size: ch_size,
                slot: FontSlot::Bold,
                text: line,
            });
            y -= ch_size * 1.5;
        }
        y -= spec.line_height * 0.9;

        for (s_idx, scene) in chapter.scenes.iter().enumerate() {
            if s_idx > 0 {
                y -= spec.line_height * 0.6;
                if y < spec.margin_bottom + spec.line_height * 2.0 {
                    pages.push(cur);
                    cur = PdfPage::default();
                    y = spec.page_h - spec.margin_top;
                }
                let dinkus = book.options.effective_dinkus();
                let dw = measure_text(&dinkus, spec.font_size, FontSlot::Regular, spec.monospace);
                cur.ops.push(PdfDrawOp {
                    x: ((spec.page_w - dw) * 0.5).max(spec.margin_side),
                    y,
                    size: spec.font_size,
                    slot: FontSlot::Regular,
                    text: dinkus,
                });
                y -= spec.line_height * 1.4;
            }

            let mut suppress_indent = true;
            for block in &scene.blocks {
                match block {
                    CompiledBlock::Heading { level, text } => {
                        y -= spec.line_height * 0.5;
                        let h_size = match level {
                            1 => spec.font_size + 3.0,
                            2 => spec.font_size + 1.5,
                            _ => spec.font_size + 0.5,
                        };
                        for line in wrap_plain_lines(
                            text,
                            spec.text_width(),
                            h_size,
                            FontSlot::Bold,
                            spec.monospace,
                        ) {
                            if y < spec.margin_bottom + spec.line_height {
                                pages.push(cur);
                                cur = PdfPage::default();
                                y = spec.page_h - spec.margin_top;
                            }
                            cur.ops.push(PdfDrawOp {
                                x: spec.margin_side,
                                y,
                                size: h_size,
                                slot: FontSlot::Bold,
                                text: line,
                            });
                            y -= h_size * 1.45;
                        }
                        suppress_indent = true;
                    }
                    CompiledBlock::SceneBreak => {
                        y -= spec.line_height * 0.5;
                        if y < spec.margin_bottom + spec.line_height {
                            pages.push(cur);
                            cur = PdfPage::default();
                            y = spec.page_h - spec.margin_top;
                        }
                        let dinkus = book.options.effective_dinkus();
                        let dw =
                            measure_text(&dinkus, spec.font_size, FontSlot::Regular, spec.monospace);
                        cur.ops.push(PdfDrawOp {
                            x: ((spec.page_w - dw) * 0.5).max(spec.margin_side),
                            y,
                            size: spec.font_size,
                            slot: FontSlot::Regular,
                            text: dinkus,
                        });
                        y -= spec.line_height * 1.2;
                        suppress_indent = true;
                    }
                    CompiledBlock::Paragraph { runs } => {
                        let indent = if suppress_indent {
                            0.0
                        } else {
                            spec.first_line_indent
                        };
                        render_styled_runs_into_pages(
                            runs,
                            spec.margin_side,
                            indent,
                            spec.text_width(),
                            spec,
                            false,
                            &mut cur,
                            &mut pages,
                            &mut y,
                        );
                        suppress_indent = false;
                    }
                    CompiledBlock::BlockQuote { runs } => {
                        y -= spec.line_height * 0.3;
                        let quote_margin = 20.0;
                        render_styled_runs_into_pages(
                            runs,
                            spec.margin_side + quote_margin,
                            0.0,
                            (spec.text_width() - quote_margin * 2.0).max(120.0),
                            spec,
                            true,
                            &mut cur,
                            &mut pages,
                            &mut y,
                        );
                        y -= spec.line_height * 0.3;
                        suppress_indent = true;
                    }
                    CompiledBlock::CodeBlock(code) => {
                        for raw_line in code.lines() {
                            if y < spec.margin_bottom + spec.line_height {
                                pages.push(cur);
                                cur = PdfPage::default();
                                y = spec.page_h - spec.margin_top;
                            }
                            cur.ops.push(PdfDrawOp {
                                x: spec.margin_side + 12.0,
                                y,
                                size: (spec.font_size - 1.0).max(8.5),
                                slot: FontSlot::Regular,
                                text: raw_line.to_string(),
                            });
                            y -= spec.line_height;
                        }
                        suppress_indent = true;
                    }
                }
            }
        }

        pages.push(cur);
    }

    (pages, chapter_rel_pages)
}

#[allow(clippy::too_many_arguments)]
fn render_styled_runs_into_pages(
    runs: &[InlineRun],
    base_x: f32,
    first_line_indent: f32,
    avail_width: f32,
    spec: &PdfLayoutSpec,
    force_italic: bool,
    cur: &mut PdfPage,
    pages: &mut Vec<PdfPage>,
    y: &mut f32,
) {
    let words = tokenize_runs(runs, force_italic);
    if words.is_empty() {
        return;
    }

    let space_w = measure_text(" ", spec.font_size, FontSlot::Regular, spec.monospace);
    let mut line_words: Vec<StyledWord> = Vec::new();
    let mut is_first_line = true;
    let mut x_cursor = first_line_indent;

    for word in words {
        let word_w = measure_text(&word.text, spec.font_size, word.slot, spec.monospace);
        let needed = if line_words.is_empty() {
            word_w
        } else {
            space_w + word_w
        };

        if !line_words.is_empty() && x_cursor + needed > avail_width {
            flush_word_line(
                &line_words,
                base_x + if is_first_line { first_line_indent } else { 0.0 },
                spec,
                cur,
                pages,
                y,
            );
            line_words.clear();
            is_first_line = false;
            x_cursor = word_w;
            line_words.push(word);
        } else {
            x_cursor += needed;
            line_words.push(word);
        }
    }

    if !line_words.is_empty() {
        flush_word_line(
            &line_words,
            base_x + if is_first_line { first_line_indent } else { 0.0 },
            spec,
            cur,
            pages,
            y,
        );
    }
}

fn flush_word_line(
    words: &[StyledWord],
    start_x: f32,
    spec: &PdfLayoutSpec,
    cur: &mut PdfPage,
    pages: &mut Vec<PdfPage>,
    y: &mut f32,
) {
    if *y < spec.margin_bottom + spec.line_height * 0.5 {
        let finished = std::mem::take(cur);
        pages.push(finished);
        *y = spec.page_h - spec.margin_top;
    }

    // Coalesce adjacent words with the same font slot into single draw operations.
    let mut x = start_x;
    let space_w = measure_text(" ", spec.font_size, FontSlot::Regular, spec.monospace);
    let mut idx = 0;
    while idx < words.len() {
        let slot = words[idx].slot;
        let mut combined = words[idx].text.clone();
        idx += 1;
        while idx < words.len() && words[idx].slot == slot {
            combined.push(' ');
            combined.push_str(&words[idx].text);
            idx += 1;
        }
        let seg_w = measure_text(&combined, spec.font_size, slot, spec.monospace);
        cur.ops.push(PdfDrawOp {
            x,
            y: *y,
            size: spec.font_size,
            slot,
            text: combined,
        });
        x += seg_w + space_w;
    }

    *y -= spec.line_height;
}

fn tokenize_runs(runs: &[InlineRun], force_italic: bool) -> Vec<StyledWord> {
    let mut out = Vec::new();
    for run in runs {
        let italic = run.italic || force_italic;
        let slot = match (run.bold, italic) {
            (true, true) => FontSlot::BoldItalic,
            (true, false) => FontSlot::Bold,
            (false, true) => FontSlot::Italic,
            (false, false) => FontSlot::Regular,
        };
        for tok in run.text.split_whitespace() {
            if !tok.is_empty() {
                out.push(StyledWord {
                    text: tok.to_string(),
                    slot,
                });
            }
        }
    }
    out
}

fn wrap_plain_lines(
    text: &str,
    max_width: f32,
    size: f32,
    slot: FontSlot,
    monospace: bool,
) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let candidate = if current.is_empty() {
            word.to_string()
        } else {
            format!("{current} {word}")
        };
        if !current.is_empty() && measure_text(&candidate, size, slot, monospace) > max_width {
            lines.push(current);
            current = word.to_string();
        } else {
            current = candidate;
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

fn measure_text(text: &str, size: f32, slot: FontSlot, monospace: bool) -> f32 {
    if monospace {
        return text.chars().count() as f32 * size * 0.60;
    }
    let bold_factor = match slot {
        FontSlot::Bold | FontSlot::BoldItalic => 1.05,
        _ => 1.0,
    };
    let units: f32 = text
        .chars()
        .map(|c| match c {
            ' ' => 0.27,
            'i' | 'l' | 'I' | '.' | ',' | ':' | ';' | '!' | '\'' | '‘' | '’' => 0.29,
            'f' | 'j' | 'r' | 't' | '(' | ')' | '-' => 0.35,
            'm' | 'w' | 'M' | 'W' | '—' | '…' => 0.82,
            c if c.is_uppercase() => 0.66,
            _ => 0.49,
        })
        .sum();
    units * size * bold_factor
}

/// Encodes pages + font objects into a standards-compliant PDF 1.7 binary buffer.
fn encode_pdf_document(pages: &[PdfPage], spec: &PdfLayoutSpec) -> Vec<u8> {
    // Object numbering:
    // 1: Catalog
    // 2: Pages
    // 3..=6: Font objects (/F1..=/F4)
    // For each page i (0..pages.len()):
    //   7 + 2*i     : Page object
    //   7 + 2*i + 1 : Content stream object
    let font_names = if spec.monospace {
        [
            "Courier",
            "Courier-Bold",
            "Courier-Oblique",
            "Courier-BoldOblique",
        ]
    } else {
        [
            "Times-Roman",
            "Times-Bold",
            "Times-Italic",
            "Times-BoldItalic",
        ]
    };

    let total_objects = 6 + pages.len() * 2;
    let mut offsets = vec![0usize; total_objects + 1];
    let mut buf: Vec<u8> = Vec::with_capacity(16_384);

    buf.extend_from_slice(b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n");

    // 1: Catalog
    offsets[1] = buf.len();
    buf.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");

    // 2: Pages
    offsets[2] = buf.len();
    let kids: String = (0..pages.len())
        .map(|i| format!("{} 0 R", 7 + 2 * i))
        .collect::<Vec<_>>()
        .join(" ");
    write!(
        &mut buf,
        "2 0 obj\n<< /Type /Pages /Kids [ {kids} ] /Count {} >>\nendobj\n",
        pages.len()
    )
    .expect("vec write");

    // 3..=6: Type1 Standard Fonts with WinAnsiEncoding
    for (idx, base_font) in font_names.iter().enumerate() {
        let obj_id = 3 + idx;
        offsets[obj_id] = buf.len();
        write!(
            &mut buf,
            "{obj_id} 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /{base_font} /Encoding /WinAnsiEncoding >>\nendobj\n"
        )
        .expect("vec write");
    }

    // Pages & Content Streams
    for (i, page) in pages.iter().enumerate() {
        let page_obj_id = 7 + 2 * i;
        let stream_obj_id = page_obj_id + 1;

        let stream_bytes = encode_page_stream(page);

        offsets[page_obj_id] = buf.len();
        write!(
            &mut buf,
            "{page_obj_id} 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [ 0 0 {:.2} {:.2} ] /Resources << /Font << /F1 3 0 R /F2 4 0 R /F3 5 0 R /F4 6 0 R >> >> /Contents {stream_obj_id} 0 R >>\nendobj\n",
            spec.page_w, spec.page_h
        )
        .expect("vec write");

        offsets[stream_obj_id] = buf.len();
        write!(
            &mut buf,
            "{stream_obj_id} 0 obj\n<< /Length {} >>\nstream\n",
            stream_bytes.len()
        )
        .expect("vec write");
        buf.extend_from_slice(&stream_bytes);
        buf.extend_from_slice(b"\nendstream\nendobj\n");
    }

    let xref_offset = buf.len();
    write!(&mut buf, "xref\n0 {}\n", total_objects + 1).expect("vec write");
    buf.extend_from_slice(b"0000000000 65535 f \n");
    for offset in offsets.iter().skip(1) {
        writeln!(&mut buf, "{offset:010} 00000 n ").expect("vec write");
    }

    write!(
        &mut buf,
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n",
        total_objects + 1
    )
    .expect("vec write");

    buf
}

fn encode_page_stream(page: &PdfPage) -> Vec<u8> {
    let mut out = Vec::with_capacity(page.ops.len() * 48);
    for op in &page.ops {
        out.extend_from_slice(b"BT ");
        write!(
            &mut out,
            "{} {:.2} Tf {:.2} {:.2} Td (",
            op.slot.pdf_name(),
            op.size,
            op.x,
            op.y
        )
        .expect("vec write");
        encode_win_ansi_literal(&op.text, &mut out);
        out.extend_from_slice(b") Tj ET\n");
    }
    out
}

/// Maps Unicode prose characters (including curly quotes, em-dashes, ellipses, dinkus, and
/// Latin-1 accented characters) to Windows-1252 (`WinAnsiEncoding`) PDF string literal bytes.
fn encode_win_ansi_literal(text: &str, out: &mut Vec<u8>) {
    for ch in text.chars() {
        let mapped: Option<u8> = match ch {
            '(' => {
                out.extend_from_slice(b"\\(");
                None
            }
            ')' => {
                out.extend_from_slice(b"\\)");
                None
            }
            '\\' => {
                out.extend_from_slice(b"\\\\");
                None
            }
            '\n' | '\r' | '\t' => Some(b' '),
            c if (0x20..=0x7E).contains(&(c as u32)) => Some(c as u8),
            '€' => Some(0x80),
            '…' => Some(0x85),
            '‘' => Some(0x91),
            '’' => Some(0x92),
            '“' => Some(0x93),
            '”' => Some(0x94),
            '•' | '✦' | '❦' => Some(0x95),
            '–' => Some(0x96),
            '—' => Some(0x97),
            c if (0xA0..=0xFF).contains(&(c as u32)) => Some(c as u8),
            _ => Some(b'*'),
        };

        if let Some(byte) = mapped {
            if byte >= 0x80 {
                write!(out, "\\{byte:03o}").expect("octal write");
            } else {
                out.push(byte);
            }
        }
    }
}
