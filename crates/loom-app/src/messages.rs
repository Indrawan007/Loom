//! Pesan (input) komponen `App`.
//!
//! Enum `AppMsg` diekstrak dari `app.rs` sebagai langkah keempat pemecahan
//! berkas itu (lihat `docs/AUDIT_BATCH2.md` §3). `app.rs` me-re-export
//! `AppMsg`, jadi semua pemanggil lama (`use crate::app::AppMsg`) tetap
//! berlaku tanpa perubahan — perilaku tidak berubah.

use std::path::PathBuf;

use loom_core::{CompileFormat, CompileOptions, EditorFontFamily};

use crate::state::{AppTheme, InspectorTab};

#[derive(Debug, Clone)]
pub enum AppMsg {
    /// Opens a native folder chooser to load an existing Vault.
    RequestOpenVaultDialog,
    /// Opens a native folder chooser to initialize a brand-new Loom Vault.
    RequestInitVaultDialog,
    /// Opens the bundled `examples/sample-vault` starter project if available.
    OpenSampleVault,
    /// Loads the Vault at `PathBuf`.
    LoadVault(PathBuf),
    /// Initializes a new Vault scaffold at `PathBuf` and opens it.
    InitVaultAt(PathBuf),
    /// Reloads the active Vault directory tree and SQLite index from disk.
    ReloadVault,
    /// Triggered by `notify` background watcher when `.md` files are modified outside Loom.
    ExternalFilesChanged(Vec<PathBuf>),
    /// Opens a specific Markdown document inside the primary center editor.
    OpenDocument(PathBuf),
    /// Opens a reference note or scene inside the right-hand Split View pane.
    OpenInSplitView(PathBuf),
    /// Toggles the Split View reference pane (`Ctrl+Shift+\`).
    ToggleSplitView,
    /// Closes the Split View reference pane.
    CloseSplitView,
    /// Triggered when the user edits the Split View reference buffer.
    SplitBufferEdited(String),
    /// Debounced 2-second auto-save timer tick for the Split View buffer.
    SplitAutoSaveTick(u64),
    /// Opens an entire Chapter folder in Continuous Mode (*Scrivenings*).
    OpenChapterScrivenings(String),
    /// Updates Right Inspector context when keyboard focus enters a scene inside Scrivenings.
    ScriveningsFocusScene(PathBuf),
    /// Triggered whenever a scene inside Continuous Mode (*Scrivenings*) is edited.
    ScriveningsSceneEdited { path: PathBuf, content: String },
    /// Debounced 2-second auto-save timer tick for a Scrivenings scene.
    ScriveningsAutoSaveTick { path: PathBuf, rev: u64 },
    /// Triggered whenever the user edits the active single-scene buffer in `GtkSourceView`.
    BufferEdited(String),
    /// Debounced 2-second auto-save timer tick carrying the edit revision at schedule time.
    AutoSaveTick(u64),
    /// Immediately writes any pending buffer modifications atomically (`Ctrl+S` or file switch).
    SaveNow,
    ResolveConflict { path: PathBuf, original_local: String, disk: String, merged: Option<String> },
    SaveConflictCopy { path: PathBuf, original_local: String, content: String, output: PathBuf },
    RequestQuit,
    /// Triggered when the user edits Status, POV, Synopsis, or Author Notes in Right Inspector.
    InspectorMetadataEdited,
    /// Adds or updates a custom YAML Frontmatter key-value property from the Properties Table UI.
    UpsertExtraProperty { key: String, value: String },
    /// Removes a custom YAML Frontmatter property key from the Properties Table UI.
    RemoveExtraProperty(String),
    /// Opens the Quick Switcher (`Ctrl+K` / `Ctrl+P`).
    ToggleQuickSwitcher,
    /// Refreshes Quick Switcher results from SQLite as the user types.
    QuickSearchChanged(String),
    /// Creates a new Scene `.md` file inside `Manuscript/<chapter>/`.
    CreateScene { chapter: String, title: String },
    CreateChapter(String),
    RequestSceneInChapter(String),
    RequestRenameChapter,
    RequestRenameChapterFor(String),
    RenameChapter { chapter: String, title: String },
    /// Creates a new Worldbuilding `.md` note inside `Worldbuilding/<category>/`.
    CreateLoreNote { category: String, title: String },
    /// Resolves or creates a `[[WikiLink]]` target on `Ctrl+Click` / `Ctrl+Shift+Click`.
    FollowOrCreateWikiLink {
        target: String,
        open_in_split: bool,
    },
    /// Reorders a Manuscript scene via Drag-and-Drop and saves `.loom/project.toml`.
    ReorderManuscript { dragged: PathBuf, target: PathBuf },
    /// Moves a Manuscript scene up (`-1`) or down (`+1`) within its Chapter.
    MoveManuscriptOffset { path: PathBuf, offset: isize },
    /// Soft-deletes the active document into `.loom/trash/`.
    MoveActiveToTrash,
    ConfirmTrashEntry(PathBuf),
    ConfirmTrashChapter(String),
    TrashEntry(PathBuf),
    TrashChapter(String),
    /// Restores a soft-deleted document from `.loom/trash/`.
    RestoreFromTrash(String),
    ConfirmPermanentDelete(String),
    PermanentDelete(String),
    /// Captures a local Snapshot of the active document (`Ctrl+Shift+S` or Inspector button).
    TakeSnapshot(Option<String>),
    /// Restores a specific Snapshot ID onto the active document (auto-backing up current text first).
    RestoreSnapshot(String),
    /// Updates Daily Writing Goal and Total Manuscript Word Goal in `.loom/project.toml`.
    UpdateTargets {
        daily_words: usize,
        manuscript_words: usize,
    },
    /// Toggles the Left Binder sidebar (`Ctrl+\`).
    ToggleBinder,
    /// Toggles the Right Inspector sidebar (`Ctrl+Alt+I`).
    ToggleInspector,
    /// Toggles Distraction-Free / Zen Mode (`Ctrl+Shift+D` / `F11`).
    ToggleDistractionFree,
    /// Exits Zen Mode cleanly when `Escape` or the corner restore button is triggered.
    ExitZenMode,
    /// Toggles Hybrid Live-Preview vs Pure Source Mode (`Ctrl+M`).
    ToggleLivePreview,
    /// Toggles Focus Mode paragraph dimming (`Ctrl+Shift+F`).
    ToggleFocusMode,
    /// Toggles Typewriter vertical centering (`Ctrl+Shift+T`).
    ToggleTypewriterMode,
    /// Toggles Smart Typography (`—`, `…`, curly quotes).
    ToggleSmartTypography,
    /// Switches color scheme (`System`, `Light`, `Dark`, `Sepia`).
    SetTheme(AppTheme),
    /// Synchronizes `GtkSourceView` syntax scheme when system dark-mode preference changes.
    SyncEditorColorScheme,
    /// Toggles the interactive Corkboard index-card view (`Ctrl+Shift+C`).
    ToggleCorkboard,
    /// Switches workspace back from Corkboard to the active prose Editor.
    ShowEditorView,
    /// Switches the active section tab inside the Right Inspector.
    SetInspectorTab(InspectorTab),
    /// Opens a specific Chapter inside the Corkboard view.
    OpenChapterCorkboard(String),
    /// Filters the Corkboard view to a specific Chapter (`Some`) or all Chapters (`None`).
    SetCorkboardFilter(Option<String>),
    /// Saves inline-edited synopsis from a Corkboard index card to YAML Frontmatter.
    UpdateCardSynopsis { path: PathBuf, synopsis: String },
    /// Opens the modal Manuscript Compiler & Book Export dialog (`Ctrl+Shift+E`).
    OpenCompilerDialog,
    /// Opens the modal Project & Vault Settings dialog (`Pengaturan Proyek & Vault`).
    OpenProjectSettingsDialog,
    /// Saves updated book metadata and writing goals to `.loom/project.toml`.
    SaveProjectSettings {
        title: String,
        subtitle: String,
        author: String,
        language: String,
        daily_words: usize,
        manuscript_words: usize,
    },
    /// Closes the currently open Vault cleanly and returns to the Welcome Studio Hub.
    CloseVault,
    /// Executes manuscript compilation and exports to the chosen file path.
    RunCompileExport {
        options: CompileOptions,
        format: CompileFormat,
        output_path: PathBuf,
    },
    /// Updates the editor font family (`Serif`, `Sans`, `Monospace`).
    SetFontFamily(EditorFontFamily),
    /// Adjusts the editor font size by `delta` points (clamped `11..=26`).
    AdjustFontSize(i32),
    /// Sets maximum editor prose column width (`max_line_width_px`).
    SetMaxColumnWidth(u32),
    /// Sets editor wrapped-line vertical spacing (`line_spacing_px`).
    SetLineSpacing(u32),
}
