//! `loom-core` — Pure Rust backend engine for **Loom**.
//!
//! Provides local-first Vault scanning, ULID-backed custom Binder ordering,
//! SQLite (`rusqlite`) graph indexing for `[[WikiLinks]]` & `#tags`, background
//! file watching (`notify`), Hybrid Live-Preview span computation (`pulldown-cmark`),
//! YAML Frontmatter parsing & live mutation, Smart Typography, local Snapshots,
//! `.loom/trash/` soft-delete, Daily Writing Goal tracking, Manuscript Compilation
//! & multi-format publishing (`.md`, `.epub`, `.pdf`, `.docx`, `.typ`), and atomic saving.

pub mod compiler;
pub mod error;
pub mod formatting;
pub mod frontmatter;
pub mod goals;
pub mod index;
pub mod live_preview;
pub mod pdf_export;
pub mod project;
pub mod snapshot;
pub mod stats;
pub mod storage;
pub mod time_util;
pub mod trash;
pub mod typography;
pub mod vault;
pub mod watcher;
pub mod wikilinks;

pub use compiler::{
    chapter_heading_label, compile_and_export, compile_vault, export_compiled_book,
    humanize_chapter_folder, render_compiled_markdown, render_typst_source,
    sanitize_manuscript_prose, CompileFormat, CompileOptions, CompilePreset, CompileSummary,
    CompiledBlock, CompiledBook, CompiledChapter, CompiledScene, InlineRun,
};
pub use error::{LoomError, Result};
pub use formatting::{apply_format_command, FormatCommand, TextEdit};
pub use frontmatter::{
    parse_document, render_document, split_frontmatter, update_frontmatter_in_raw,
    DocumentFrontmatter, ParsedDocument, SceneStatus,
};
pub use goals::{DailyGoalSnapshot, DailyWritingTracker};
pub use index::{BacklinkHit, HoverPreviewData, VaultIndex, WikiLinkCandidate};
pub use live_preview::{compute_live_preview_spans, LivePreviewKind, LivePreviewSpan};
pub use project::{
    BinderOrder, BookMetadata, EditorAppearance, EditorFontFamily, ProjectConfig, WritingTargets,
};
pub use snapshot::{
    create_snapshot, list_snapshots, read_snapshot_content, restore_snapshot, summarize_diff,
    SnapshotDiffSummary, SnapshotRecord,
};
pub use stats::TextStats;
pub use storage::{read_text_file, write_atomic};
pub use trash::{list_trashed_files, move_file_to_trash, restore_trashed_file, TrashRecord};
pub use typography::{evaluate_smart_typography, TypographyReplacement};
pub use vault::{Vault, VaultEntry, VaultSection};
pub use watcher::VaultWatcher;
pub use wikilinks::{
    detect_open_wikilink_query, extract_links_and_tags, normalize_link_key,
    wikilink_at_char_offset, ExtractedLinksAndTags, OpenWikiLinkQuery, TagOccurrence,
    WikiLinkOccurrence,
};
