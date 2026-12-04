use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use loom_core::{
    compile_and_export, parse_document, read_snapshot_content, read_text_file, summarize_diff,
    update_frontmatter_in_raw, write_atomic, CompileFormat, CompileOptions, DailyGoalSnapshot,
    EditorAppearance, EditorFontFamily, SceneStatus, TextStats, Vault, VaultSection, VaultWatcher,
};
use relm4::adw;
use relm4::adw::prelude::*;
use relm4::factory::FactoryVecDeque;
use relm4::gtk;
use relm4::gtk::gdk;
use relm4::gtk::glib;
use relm4::{ComponentParts, ComponentSender, RelmWidgetExt, SimpleComponent};

use crate::binder::{BinderItem, BinderItemInit, BinderItemMsg, BinderOutput};
use crate::compiler_dialog::{show_compiler_dialog, show_project_settings_dialog};
use crate::corkboard::CorkboardView;
use crate::editor::{EditorPrefs, MarkdownEditor, WikiLinkNavAction};
use crate::frontmatter_bar::FrontmatterPropertiesBar;
use crate::i18n::{format_count, humanize_group_name, UiLocale};
use crate::inspector_lists::{
    BacklinkRowInit, BacklinkRowItem, BacklinkRowOutput, SnapshotRowInit, SnapshotRowItem,
    SnapshotRowOutput, TrashRowInit, TrashRowItem, TrashRowOutput,
};
use crate::scrivenings::ScriveningsChapterView;
use crate::shortcuts::install_window_shortcuts;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppTheme {
    System,
    Light,
    Dark,
    Sepia,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CenterState {
    Welcome,
    EmptyVault,
    Editor,
    Scrivenings,
    Corkboard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InspectorTab {
    #[default]
    Notes,
    Links,
    Goals,
}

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
    ToggleReaderMode,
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

struct InspectorControls {
    status_dropdown: gtk::DropDown,
    status_sig: glib::SignalHandlerId,
    pov_entry: gtk::Entry,
    pov_sig: glib::SignalHandlerId,
    synopsis_view: gtk::TextView,
    synopsis_buf: gtk::TextBuffer,
    synopsis_sig: glib::SignalHandlerId,
    notes_view: gtk::TextView,
    notes_buf: gtk::TextBuffer,
    notes_sig: glib::SignalHandlerId,
}

impl InspectorControls {
    fn new(sender: &ComponentSender<App>) -> Self {
        let status_dropdown = gtk::DropDown::from_strings(&[
            "— No Status —",
            "To Do",
            "First Draft",
            "Revised",
            "Final",
        ]);
        status_dropdown.set_hexpand(true);
        let status_sig = {
            let tx = sender.input_sender().clone();
            status_dropdown.connect_selected_notify(move |_| {
                let _ = tx.send(AppMsg::InspectorMetadataEdited);
            })
        };

        let pov_entry = gtk::Entry::new();
        pov_entry.set_placeholder_text(Some("e.g. Alex Morgan"));
        pov_entry.set_hexpand(true);
        let pov_sig = {
            let tx = sender.input_sender().clone();
            pov_entry.connect_changed(move |_| {
                let _ = tx.send(AppMsg::InspectorMetadataEdited);
            })
        };

        let synopsis_buf = gtk::TextBuffer::new(None);
        let synopsis_view = gtk::TextView::with_buffer(&synopsis_buf);
        synopsis_view.set_wrap_mode(gtk::WrapMode::WordChar);
        synopsis_view.set_height_request(72);
        synopsis_view.add_css_class("inspector-editor-box");
        let synopsis_sig = {
            let tx = sender.input_sender().clone();
            synopsis_buf.connect_changed(move |_| {
                let _ = tx.send(AppMsg::InspectorMetadataEdited);
            })
        };

        let notes_buf = gtk::TextBuffer::new(None);
        let notes_view = gtk::TextView::with_buffer(&notes_buf);
        notes_view.set_wrap_mode(gtk::WrapMode::WordChar);
        notes_view.set_height_request(72);
        notes_view.add_css_class("inspector-editor-box");
        let notes_sig = {
            let tx = sender.input_sender().clone();
            notes_buf.connect_changed(move |_| {
                let _ = tx.send(AppMsg::InspectorMetadataEdited);
            })
        };

        Self {
            status_dropdown,
            status_sig,
            pov_entry,
            pov_sig,
            synopsis_view,
            synopsis_buf,
            synopsis_sig,
            notes_view,
            notes_buf,
            notes_sig,
        }
    }

    fn sync_from_metadata(
        &self,
        status: Option<SceneStatus>,
        pov: Option<&str>,
        synopsis: Option<&str>,
        notes: Option<&str>,
    ) {
        let desired_idx = SceneStatus::to_dropdown_index(status);
        if self.status_dropdown.selected() != desired_idx {
            self.status_dropdown.block_signal(&self.status_sig);
            self.status_dropdown.set_selected(desired_idx);
            self.status_dropdown.unblock_signal(&self.status_sig);
        }

        let desired_pov = pov.unwrap_or("");
        if self.pov_entry.text().as_str() != desired_pov {
            self.pov_entry.block_signal(&self.pov_sig);
            self.pov_entry.set_text(desired_pov);
            self.pov_entry.unblock_signal(&self.pov_sig);
        }

        let desired_synopsis = synopsis.unwrap_or("");
        let cur_syn = buffer_text(&self.synopsis_buf);
        if cur_syn != desired_synopsis {
            self.synopsis_buf.block_signal(&self.synopsis_sig);
            self.synopsis_buf.set_text(desired_synopsis);
            self.synopsis_buf.unblock_signal(&self.synopsis_sig);
        }

        let desired_notes = notes.unwrap_or("");
        let cur_notes = buffer_text(&self.notes_buf);
        if cur_notes != desired_notes {
            self.notes_buf.block_signal(&self.notes_sig);
            self.notes_buf.set_text(desired_notes);
            self.notes_buf.unblock_signal(&self.notes_sig);
        }
    }

    fn read_values(&self) -> (Option<SceneStatus>, Option<String>, Option<String>, Option<String>) {
        let status = SceneStatus::from_dropdown_index(self.status_dropdown.selected());
        let pov = non_empty_trimmed(self.pov_entry.text().as_str());
        let synopsis = non_empty_trimmed(&buffer_text(&self.synopsis_buf));
        let notes = non_empty_trimmed(&buffer_text(&self.notes_buf));
        (status, pov, synopsis, notes)
    }
}

struct QuickSwitcherWidgets {
    popover: gtk::Popover,
    search_entry: gtk::Entry,
    results_box: gtk::Box,
}

impl QuickSwitcherWidgets {
    fn new(sender: &ComponentSender<App>) -> Self {
        let popover = gtk::Popover::new();
        let vbox = gtk::Box::new(gtk::Orientation::Vertical, 6);
        vbox.set_margin_top(10);
        vbox.set_margin_bottom(10);
        vbox.set_margin_start(10);
        vbox.set_margin_end(10);
        vbox.set_width_request(330);

        let search_entry = gtk::Entry::new();
        search_entry.set_placeholder_text(Some(
            "Search scenes, characters, or #tags...",
        ));

        let scroller = gtk::ScrolledWindow::new();
        scroller.set_hscrollbar_policy(gtk::PolicyType::Never);
        scroller.set_min_content_height(210);
        let results_box = gtk::Box::new(gtk::Orientation::Vertical, 2);
        scroller.set_child(Some(&results_box));

        {
            let tx = sender.input_sender().clone();
            search_entry.connect_changed(move |entry| {
                let _ = tx.send(AppMsg::QuickSearchChanged(entry.text().to_string()));
            });
        }

        vbox.append(&search_entry);
        vbox.append(&scroller);
        popover.set_child(Some(&vbox));

        Self {
            popover,
            search_entry,
            results_box,
        }
    }

    fn populate_results(&self, vault: Option<&Vault>, query: &str, sender: &ComponentSender<App>) {
        while let Some(child) = self.results_box.first_child() {
            self.results_box.remove(&child);
        }

        let Some(vault) = vault else {
            return;
        };

        let matches = vault.quick_search(query, 14);
        if matches.is_empty() {
            let empty_lbl = gtk::Label::new(Some("No matching notes."));
            empty_lbl.add_css_class("inspector-stat-label");
            self.results_box.append(&empty_lbl);
            return;
        }

        for cand in matches {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 4);

            let open_btn = gtk::Button::new();
            open_btn.add_css_class("flat");
            open_btn.set_hexpand(true);

            let icon_name = if cand.is_worldbuilding {
                "user-bookmarks-symbolic"
            } else {
                "document-text-symbolic"
            };
            let row_content = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            let icon_img = gtk::Image::from_icon_name(icon_name);
            icon_img.set_pixel_size(14);
            icon_img.set_opacity(0.62);
            icon_img.set_valign(gtk::Align::Center);

            let text_col = gtk::Box::new(gtk::Orientation::Vertical, 1);
            text_col.set_hexpand(true);
            let top_line = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            let title_lbl = gtk::Label::new(Some(&cand.title));
            title_lbl.set_hexpand(true);
            title_lbl.set_halign(gtk::Align::Start);
            title_lbl.set_ellipsize(gtk::pango::EllipsizeMode::End);
            let grp_lbl = gtk::Label::new(Some(&humanize_group_name(&cand.group)));
            grp_lbl.add_css_class("word-pill");
            top_line.append(&title_lbl);
            top_line.append(&grp_lbl);
            text_col.append(&top_line);

            if let Some(syn) = &cand.synopsis {
                let syn_lbl = gtk::Label::new(Some(syn));
                syn_lbl.set_halign(gtk::Align::Start);
                syn_lbl.set_ellipsize(gtk::pango::EllipsizeMode::End);
                syn_lbl.add_css_class("inspector-stat-label");
                text_col.append(&syn_lbl);
            }
            row_content.append(&icon_img);
            row_content.append(&text_col);
            open_btn.set_child(Some(&row_content));

            {
                let tx = sender.input_sender().clone();
                let p = cand.path.clone();
                let pop_weak = self.popover.downgrade();
                open_btn.connect_clicked(move |_| {
                    if let Some(pop) = pop_weak.upgrade() {
                        pop.popdown();
                    }
                    let _ = tx.send(AppMsg::OpenDocument(p.clone()));
                });
            }

            let split_btn = gtk::Button::from_icon_name("view-dual-symbolic");
            split_btn.add_css_class("flat");
            split_btn.set_tooltip_text(Some("Open in Split View"));
            {
                let tx = sender.input_sender().clone();
                let p = cand.path.clone();
                let pop_weak = self.popover.downgrade();
                split_btn.connect_clicked(move |_| {
                    if let Some(pop) = pop_weak.upgrade() {
                        pop.popdown();
                    }
                    let _ = tx.send(AppMsg::OpenInSplitView(p.clone()));
                });
            }

            row.append(&open_btn);
            row.append(&split_btn);
            self.results_box.append(&row);
        }
    }
}

fn buffer_text(buf: &gtk::TextBuffer) -> String {
    let start = buf.start_iter();
    let end = buf.end_iter();
    buf.text(&start, &end, false).to_string()
}

fn non_empty_trimmed(s: &str) -> Option<String> {
    let t = s.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}

pub struct App {
    main_window: adw::ApplicationWindow,
    toast_overlay: adw::ToastOverlay,
    editor: MarkdownEditor,
    split_editor: MarkdownEditor,
    frontmatter_bar: FrontmatterPropertiesBar,
    scrivenings: ScriveningsChapterView,
    corkboard: CorkboardView,
    typography_css: gtk::CssProvider,
    inspector_controls: InspectorControls,
    quick_switcher: QuickSwitcherWidgets,
    split_picker_box: gtk::Box,
    split_picker_pop: gtk::Popover,

    vault: Option<Vault>,
    watcher: Option<VaultWatcher>,
    disk_baselines: HashMap<PathBuf, String>,
    conflict_window: Option<gtk::Window>,
    conflict_sender: relm4::Sender<AppMsg>,

    manuscript_items: FactoryVecDeque<BinderItem>,
    worldbuilding_items: FactoryVecDeque<BinderItem>,
    backlinks_items: FactoryVecDeque<BacklinkRowItem>,
    snapshots_items: FactoryVecDeque<SnapshotRowItem>,
    trash_items: FactoryVecDeque<TrashRowItem>,

    scrivenings_chapter: Option<String>,
    scrivenings_dirty: HashMap<PathBuf, u64>,

    show_corkboard: bool,
    corkboard_filter: Option<String>,

    show_split_view: bool,
    split_file: Option<PathBuf>,
    split_title: String,
    split_dirty: bool,
    split_revision: u64,

    active_file: Option<PathBuf>,
    active_title: String,
    active_group: String,
    active_rel_path: String,
    active_section: Option<VaultSection>,
    active_status: Option<SceneStatus>,
    active_pov: Option<String>,
    active_synopsis: Option<String>,
    active_notes: Option<String>,
    active_tags_line: String,
    active_stats: TextStats,
    backlink_count: usize,
    snapshot_count: usize,
    trash_count: usize,

    is_dirty: bool,
    edit_revision: u64,

    show_binder: bool,
    show_inspector: bool,
    inspector_tab: InspectorTab,
    distraction_free: bool,
    prev_sidebars: (bool, bool),
    live_preview: bool,
    reader_mode: bool,
    focus_mode: bool,
    typewriter_mode: bool,
    smart_typography: bool,
    appearance: EditorAppearance,
    locale: UiLocale,
    theme: AppTheme,
    sample_vault_path: Option<PathBuf>,
}

impl App {
    fn center_state(&self) -> CenterState {
        if self.vault.is_none() {
            CenterState::Welcome
        } else if self.show_corkboard {
            CenterState::Corkboard
        } else if self.scrivenings_chapter.is_some() {
            CenterState::Scrivenings
        } else if self.active_file.is_none() {
            CenterState::EmptyVault
        } else {
            CenterState::Editor
        }
    }

    fn current_editor_prefs(&self) -> EditorPrefs {
        EditorPrefs {
            live_preview: self.live_preview || self.reader_mode,
            reader_mode: self.reader_mode,
            focus_mode: self.focus_mode,
            typewriter_scrolling: self.typewriter_mode,
            smart_typography: self.smart_typography,
            is_dark: adw::StyleManager::default().is_dark(),
            is_sepia: self.theme == AppTheme::Sepia,
            line_spacing_px: self.appearance.line_spacing_px,
        }
    }

    fn apply_all_editor_prefs(&self) {
        self.apply_typography_css_and_margins();
        let prefs = self.current_editor_prefs();
        self.editor.apply_prefs(prefs);
        self.split_editor.apply_prefs(prefs);
        self.scrivenings.apply_prefs(prefs);
        self.frontmatter_bar.container.set_sensitive(!self.reader_mode);
        self.inspector_controls.status_dropdown.set_sensitive(!self.reader_mode);
        self.inspector_controls.pov_entry.set_editable(!self.reader_mode);
        self.inspector_controls.synopsis_view.set_editable(!self.reader_mode);
        self.inspector_controls.notes_view.set_editable(!self.reader_mode);
    }

    fn apply_typography_css_and_margins(&self) {
        let size_pt = self.appearance.font_size_pt.clamp(11, 26);
        let family_css = self.appearance.font_family.css_stack();
        let css = format!(
            ".loom-editor-view {{ font-family: {family_css}; font-size: {size_pt}pt; }}\n"
        );
        self.typography_css.load_from_string(&css);

        // The surrounding Clamp sets the maximum prose width; fixed padding keeps
        // the text comfortable on narrow windows without expanding on wide screens.
        let top_margin = if self.distraction_free { 56 } else { 32 };
        self.editor.view.set_top_margin(top_margin);
        self.editor.view.set_left_margin(40);
        self.editor.view.set_right_margin(40);
        self.frontmatter_bar.set_horizontal_margin(40);
    }

    fn persist_appearance(&mut self) {
        self.appearance.ui_locale = self.locale.code().to_string();
        if let Some(vault) = &mut self.vault {
            vault.config.appearance = self.appearance.clone();
            let _ = vault.config.save(&vault.root);
        }
    }

    fn refresh_corkboard_if_open(&self, sender: &ComponentSender<Self>) {
        if self.show_corkboard {
            self.corkboard.refresh(
                self.vault.as_ref(),
                self.corkboard_filter.as_deref(),
                self.active_file.as_ref(),
                self.locale,
                sender,
            );
        }
    }

    fn attach_vault_index_to_editors(&self) {
        let idx = self.vault.as_ref().map(|v| v.index.clone());
        self.editor.set_vault_index(idx.clone());
        self.split_editor.set_vault_index(idx.clone());
        self.scrivenings.set_vault_index(idx);
    }

    fn mark_internal_write(&self) {
        if let Some(w) = &self.watcher {
            w.mark_internal_write();
        }
    }

    fn has_any_dirty(&self) -> bool {
        self.is_dirty || self.split_dirty || !self.scrivenings_dirty.is_empty()
    }

    fn chapter_display(&self, group: &str) -> String {
        self.vault.as_ref().and_then(|v| v.config.binder.chapter_titles.get(group))
            .cloned().unwrap_or_else(|| humanize_group_name(group))
    }

    fn topbar_breadcrumb(&self) -> String {
        if self.show_corkboard {
            match &self.corkboard_filter {
                Some(ch) => format!("Corkboard  ·  {}", self.chapter_display(ch)),
                None => "Corkboard".to_string(),
            }
        } else if let Some(chapter) = &self.scrivenings_chapter {
            let dirty_mark = if !self.scrivenings_dirty.is_empty() {
                "● "
            } else {
                ""
            };
            format!(
                "{dirty_mark}{}  ·  Scrivenings",
                self.chapter_display(chapter)
            )
        } else if !self.active_title.is_empty() && self.active_file.is_some() {
            let dirty_mark = if self.is_dirty { "● " } else { "" };
            if self.active_group.is_empty() {
                format!("{dirty_mark}{}", self.active_title)
            } else {
                format!(
                    "{dirty_mark}{}  ›  {}",
                    self.chapter_display(&self.active_group),
                    self.active_title
                )
            }
        } else if let Some(vault) = &self.vault {
            vault.config.book.title.clone()
        } else {
            "Loom".to_string()
        }
    }

    fn save_state_label(&self) -> String {
        if self.active_file.is_none() && self.scrivenings_chapter.is_none() && self.split_file.is_none() {
            String::new()
        } else if self.has_any_dirty() {
            self.locale.tr("Ada perubahan yang belum disimpan", "Unsaved changes").to_string()
        } else {
            self.locale.tr("Tersimpan", "Saved").to_string()
        }
    }

    fn daily_progress(&self) -> DailyGoalSnapshot {
        self.vault
            .as_ref()
            .map(Vault::daily_goal_progress)
            .unwrap_or(DailyGoalSnapshot {
                words_today: 0,
                daily_goal: 1000,
                fraction: 0.0,
            })
    }

    fn manuscript_total_words(&self) -> usize {
        self.vault
            .as_ref()
            .map(Vault::manuscript_word_count)
            .unwrap_or(0)
    }

    fn vault_short_path(&self) -> String {
        let Some(vault) = &self.vault else {
            return String::new();
        };
        let raw = vault.root.display().to_string();
        if let Ok(home) = std::env::var("HOME") {
            if !home.is_empty() {
                if let Some(rest) = raw.strip_prefix(&home) {
                    return format!("~{rest}");
                }
            }
        }
        raw
    }

    fn vault_author_line(&self) -> String {
        let Some(vault) = &self.vault else {
            return String::new();
        };
        let author = vault.config.book.author.trim();
        let sub = vault.config.book.subtitle.trim();
        match (!author.is_empty(), !sub.is_empty()) {
            (true, true) => format!("{sub}  ·  {author}"),
            (true, false) => format!("{} {author}", self.locale.tr("Oleh", "By")),
            (false, true) => sub.to_string(),
            (false, false) => self
                .locale
                .tr("Vault Markdown Lokal", "Local Markdown Vault")
                .to_string(),
        }
    }

    fn vault_stats_line(&self) -> String {
        let Some(vault) = &self.vault else {
            return String::new();
        };
        let chapters = vault.manuscript_chapters().len();
        let scenes = vault.manuscript_scenes(None).len();
        let lore = vault
            .entries
            .iter()
            .filter(|e| e.section == VaultSection::Worldbuilding)
            .count();
        let words = format_count(vault.manuscript_word_count(), self.locale);
        match self.locale {
            UiLocale::Id => {
                format!("{chapters} Bab  ·  {scenes} Adegan  ·  {lore} Lore  ·  {words} Kata")
            }
            UiLocale::En => {
                format!("{chapters} Ch  ·  {scenes} Scenes  ·  {lore} Lore  ·  {words} Words")
            }
        }
    }

    fn binder_project_subtitle(&self) -> String {
        let Some(vault) = &self.vault else {
            return String::new();
        };
        let chapters = vault.manuscript_chapters().len();
        let scenes = vault.manuscript_scenes(None).len();
        let words = format_count(vault.manuscript_word_count(), self.locale);
        let author = vault.config.book.author.trim();
        let counts = match self.locale {
            UiLocale::Id => format!("{chapters} bab · {scenes} adegan · {words} kata"),
            UiLocale::En => format!("{chapters} ch · {scenes} scenes · {words} w"),
        };
        if author.is_empty() {
            counts
        } else {
            format!("{author}  ·  {counts}")
        }
    }

    fn manuscript_goal_words(&self) -> usize {
        self.vault
            .as_ref()
            .map(|v| v.config.targets.manuscript_words.max(1))
            .unwrap_or(80_000)
    }

    fn manuscript_goal_fraction(&self) -> f64 {
        let ratio = self.manuscript_total_words() as f64 / self.manuscript_goal_words() as f64;
        ratio.clamp(0.0, 1.0)
    }

    fn notify_toast(&self, message: &str) {
        let toast = adw::Toast::new(message);
        toast.set_timeout(3);
        self.toast_overlay.add_toast(toast);
    }

    fn active_document_live_text(&self) -> Option<String> {
        let active_path = self.active_file.as_deref()?;
        if self.scrivenings_chapter.is_some() {
            if let Some(slot) = self.scrivenings.slot_by_path(active_path) {
                return Some(slot.editor.current_text());
            }
        }
        Some(self.editor.current_text())
    }

    fn start_vault_watcher(&mut self, sender: &ComponentSender<Self>) {
        self.watcher = None;
        let Some(vault) = &self.vault else {
            return;
        };
        let tx = sender.input_sender().clone();
        match VaultWatcher::start(&vault.root, move |paths| {
            let _ = tx.send(AppMsg::ExternalFilesChanged(paths));
        }) {
            Ok(w) => {
                self.watcher = Some(w);
            }
            Err(err) => {
                tracing::warn!("Could not start filesystem watcher: {err}");
            }
        }
    }

    fn after_trash(&mut self, paths: &[PathBuf], sender: &ComponentSender<Self>) {
        let affects_active = self.active_file.as_ref().is_some_and(|p| paths.contains(p));
        let affects_scrivenings = self.scrivenings_chapter.as_ref().is_some_and(|chapter| {
            self.vault.as_ref().is_some_and(|v| {
                let folder = v.root.join("Manuscript").join(chapter);
                paths.iter().any(|p| p.starts_with(&folder))
            })
        });
        if self.split_file.as_ref().is_some_and(|p| paths.contains(p)) {
            self.split_file = None;
            self.split_dirty = false;
            self.show_split_view = false;
        }
        if affects_active || affects_scrivenings {
            self.scrivenings.clear();
            self.scrivenings_chapter = None;
            self.active_file = None;
            self.active_group.clear();
            self.active_title.clear();
            self.active_stats = TextStats::default();
            self.backlink_count = 0;
            self.snapshot_count = 0;
            self.backlinks_items.guard().clear();
            self.snapshots_items.guard().clear();
        }
        self.rebuild_binder_lists(sender);
        self.quick_switcher.populate_results(self.vault.as_ref(), "", sender);
        self.refresh_corkboard_if_open(sender);
    }

    fn rebuild_binder_lists(&mut self, sender: &ComponentSender<Self>) {
        let active = self.active_file.as_deref();

        let mut ms_guard = self.manuscript_items.guard();
        ms_guard.clear();

        let mut wb_guard = self.worldbuilding_items.guard();
        wb_guard.clear();

        let Some(vault) = &self.vault else {
            self.trash_count = 0;
            return;
        };

        for chapter in vault.manuscript_chapters() {
            let scenes = vault.scenes_in_chapter(&chapter);
            let group_display = vault.config.binder.chapter_titles.get(&chapter)
                .cloned().unwrap_or_else(|| humanize_group_name(&chapter));
            if scenes.is_empty() {
                ms_guard.push_back(BinderItemInit {
                    path: vault.root.join("Manuscript").join(&chapter), title: String::new(),
                    group: chapter, group_display, show_group_header: true,
                    is_manuscript: true, is_empty_chapter: true, words: 0, status: None, is_active: false,
                });
            } else {
                for (idx, entry) in scenes.iter().enumerate() {
                    ms_guard.push_back(BinderItemInit {
                        path: entry.path.clone(), title: entry.display_title.clone(), group: chapter.clone(),
                        group_display: group_display.clone(), show_group_header: idx == 0,
                        is_manuscript: true, is_empty_chapter: false, words: entry.stats.words,
                        status: entry.status, is_active: active == Some(entry.path.as_path()),
                    });
                }
            }
        }
        let mut prev_wb_group: Option<&str> = None;
        for entry in vault.entries.iter().filter(|e| e.section == VaultSection::Worldbuilding) {
            let show_group_header = prev_wb_group != Some(entry.group.as_str());
            prev_wb_group = Some(entry.group.as_str());
            wb_guard.push_back(BinderItemInit {
                path: entry.path.clone(), title: entry.display_title.clone(), group: entry.group.clone(),
                group_display: humanize_group_name(&entry.group), show_group_header,
                is_manuscript: false, is_empty_chapter: false, words: entry.stats.words,
                status: entry.status, is_active: active == Some(entry.path.as_path()),
            });
        }

        drop(ms_guard);
        drop(wb_guard);
        self.rebuild_trash_list();
        self.rebuild_split_picker(sender);
    }

    fn rebuild_split_picker(&self, sender: &ComponentSender<Self>) {
        while let Some(child) = self.split_picker_box.first_child() {
            self.split_picker_box.remove(&child);
        }

        let Some(vault) = &self.vault else {
            return;
        };

        // Prioritize Worldbuilding reference sheets at top of Split View picker!
        let ordered: Vec<_> = vault
            .entries
            .iter()
            .filter(|e| e.section == VaultSection::Worldbuilding)
            .chain(
                vault
                    .entries
                    .iter()
                    .filter(|e| e.section == VaultSection::Manuscript),
            )
            .collect();

        for entry in ordered {
            let icon_name = match entry.section {
                VaultSection::Worldbuilding => "user-bookmarks-symbolic",
                VaultSection::Manuscript => "document-text-symbolic",
            };
            let btn = gtk::Button::new();
            btn.add_css_class("flat");
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            let icon = gtk::Image::from_icon_name(icon_name);
            icon.set_pixel_size(13);
            icon.set_opacity(0.62);
            let title_lbl = gtk::Label::new(Some(&entry.display_title));
            title_lbl.set_hexpand(true);
            title_lbl.set_halign(gtk::Align::Start);
            title_lbl.set_ellipsize(gtk::pango::EllipsizeMode::End);
            let grp_lbl = gtk::Label::new(Some(&self.chapter_display(&entry.group)));
            grp_lbl.add_css_class("word-pill");
            row.append(&icon);
            row.append(&title_lbl);
            row.append(&grp_lbl);
            btn.set_child(Some(&row));

            let tx = sender.input_sender().clone();
            let p = entry.path.clone();
            let pop_weak = self.split_picker_pop.downgrade();
            btn.connect_clicked(move |_| {
                if let Some(pop) = pop_weak.upgrade() {
                    pop.popdown();
                }
                let _ = tx.send(AppMsg::OpenInSplitView(p.clone()));
            });
            self.split_picker_box.append(&btn);
        }
    }

    fn rebuild_trash_list(&mut self) {
        let mut guard = self.trash_items.guard();
        guard.clear();

        let Some(vault) = &self.vault else {
            self.trash_count = 0;
            return;
        };

        if let Ok(items) = vault.list_trash() {
            self.trash_count = items.len();
            for rec in items {
                guard.push_back(TrashRowInit {
                    id: rec.id,
                    title: rec.title,
                    original_rel_path: rec.original_rel_path,
                });
            }
        }
    }

    fn rebuild_backlinks_and_tags(&mut self) {
        let mut guard = self.backlinks_items.guard();
        guard.clear();

        let (Some(vault), Some(active_path)) = (&self.vault, self.active_file.as_deref()) else {
            self.backlink_count = 0;
            self.active_tags_line.clear();
            return;
        };

        let hits = vault.backlinks_for_path(active_path);
        self.backlink_count = hits.len();
        for hit in hits {
            guard.push_back(BacklinkRowInit {
                source_path: hit.source_path,
                source_title: hit.source_title,
                source_group: hit.source_group,
                line_number: hit.line_number,
                context_snippet: hit.context_snippet,
            });
        }

        let tags = vault.tags_for_path(active_path);
        if tags.is_empty() {
            self.active_tags_line.clear();
        } else {
            self.active_tags_line = tags
                .into_iter()
                .map(|t| format!("#{t}"))
                .collect::<Vec<_>>()
                .join("  ");
        }
    }

    fn rebuild_snapshots_list(&mut self) {
        let current_text = self.active_document_live_text().unwrap_or_default();

        let mut guard = self.snapshots_items.guard();
        guard.clear();

        let (Some(vault), Some(active_path)) = (&self.vault, self.active_file.as_deref()) else {
            self.snapshot_count = 0;
            return;
        };

        let doc_key = vault
            .entry_by_path(active_path)
            .map(|e| e.stable_key())
            .unwrap_or_default();

        if let Ok(records) = vault.snapshots_for(active_path) {
            self.snapshot_count = records.len();
            for rec in records {
                let delta_text = if let Ok(snap_raw) =
                    read_snapshot_content(&vault.root, &doc_key, &rec.id)
                {
                    let diff = summarize_diff(&current_text, &snap_raw);
                    match diff.word_delta.cmp(&0) {
                        std::cmp::Ordering::Equal => "same".to_string(),
                        std::cmp::Ordering::Greater => format!("+{} words", diff.word_delta),
                        std::cmp::Ordering::Less => format!("{} words", diff.word_delta),
                    }
                } else {
                    "-".to_string()
                };

                guard.push_back(SnapshotRowInit {
                    id: rec.id,
                    label: rec.label,
                    created_at: rec.created_at,
                    words: rec.words,
                    delta_text,
                });
            }
        }
    }

    fn sync_binder_selection(&mut self) {
        let active = self.active_file.as_deref();

        {
            let ms_guard = self.manuscript_items.guard();
            for idx in 0..ms_guard.len() {
                if let Some(item) = ms_guard.get(idx) {
                    let should_active = active == Some(item.path.as_path());
                    if item.is_active != should_active {
                        ms_guard.send(idx, BinderItemMsg::SetActive(should_active));
                    }
                }
            }
        }

        {
            let wb_guard = self.worldbuilding_items.guard();
            for idx in 0..wb_guard.len() {
                if let Some(item) = wb_guard.get(idx) {
                    let should_active = active == Some(item.path.as_path());
                    if item.is_active != should_active {
                        wb_guard.send(idx, BinderItemMsg::SetActive(should_active));
                    }
                }
            }
        }
    }

    fn sync_binder_item_meta_for(&mut self, target_path: &Path) {
        let Some(entry) = self.vault.as_ref().and_then(|v| v.entry_by_path(target_path)) else {
            return;
        };
        let title = entry.display_title.clone();
        let words = entry.stats.words;
        let status = entry.status;

        {
            let ms_guard = self.manuscript_items.guard();
            for idx in 0..ms_guard.len() {
                if let Some(item) = ms_guard.get(idx) {
                    if item.path == target_path {
                        ms_guard.send(
                            idx,
                            BinderItemMsg::UpdateMeta {
                                title: title.clone(),
                                words,
                                status,
                            },
                        );
                        return;
                    }
                }
            }
        }

        {
            let wb_guard = self.worldbuilding_items.guard();
            for idx in 0..wb_guard.len() {
                if let Some(item) = wb_guard.get(idx) {
                    if item.path == target_path {
                        wb_guard.send(
                            idx,
                            BinderItemMsg::UpdateMeta {
                                title,
                                words,
                                status,
                            },
                        );
                        return;
                    }
                }
            }
        }
    }

    fn apply_active_metadata_from_vault(&mut self, path: &Path, sender: &ComponentSender<Self>) {
        let mut extra_pairs = Vec::new();
        if let Some(entry) = self.vault.as_ref().and_then(|v| v.entry_by_path(path)) {
            self.active_title = entry.display_title.clone();
            self.active_group = entry.group.clone();
            self.active_rel_path = entry.rel_path.display().to_string();
            self.active_section = Some(entry.section);
            self.active_status = entry.status;
            self.active_pov = entry.pov.clone();
            self.active_synopsis = entry.synopsis.clone();
            self.active_notes = entry.notes.clone();
            self.active_stats = entry.stats;
            extra_pairs = entry.extra_properties.clone();
        }

        self.frontmatter_bar
            .sync_properties(&extra_pairs, self.active_section, sender);
        self.inspector_controls.sync_from_metadata(
            self.active_status,
            self.active_pov.as_deref(),
            self.active_synopsis.as_deref(),
            self.active_notes.as_deref(),
        );
        self.rebuild_backlinks_and_tags();
        self.rebuild_snapshots_list();
    }

    /// Present a read-only comparison without changing either version.
    fn show_save_conflict(&mut self, path: &Path, local: &str, disk: Option<&str>) {
        if self.conflict_window.as_ref().is_some_and(|window| window.is_visible()) {
            return;
        }
        let window = gtk::Window::builder()
            .title("Save Conflict")
            .transient_for(&self.main_window)
            .modal(false)
            .default_width(900)
            .default_height(550)
            .build();
        let content = gtk::Box::new(gtk::Orientation::Vertical, 8);
        content.set_margin_top(12);
        content.set_margin_bottom(12);
        content.set_margin_start(12);
        content.set_margin_end(12);
        let info = gtk::Label::new(Some(&format!(
            "The file changed outside Loom: {}\nSave was cancelled. These are the versions at the time of the conflict; the editor still contains your local changes.",
            path.display()
        )));
        info.set_wrap(true);
        info.set_xalign(0.0);
        content.append(&info);
        let panes = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        panes.set_vexpand(true);
        let mut local_view = None;
        for (heading, value) in [("Local version (edit to merge)", local), ("Version on disk", disk.unwrap_or("The file could not be read or has been deleted."))] {
            let column = gtk::Box::new(gtk::Orientation::Vertical, 4);
            column.set_hexpand(true);
            let label = gtk::Label::new(Some(heading));
            label.set_xalign(0.0);
            column.append(&label);
            let view = gtk::TextView::new();
            view.set_editable(local_view.is_none());
            if local_view.is_none() { local_view = Some(view.clone()); }
            view.set_monospace(true);
            view.buffer().set_text(value);
            let scroll = gtk::ScrolledWindow::new();
            scroll.set_vexpand(true);
            scroll.set_child(Some(&view));
            column.append(&scroll);
            panes.append(&column);
        }
        content.append(&panes);
        let actions = gtk::FlowBox::new();
        actions.set_selection_mode(gtk::SelectionMode::None);
        actions.set_min_children_per_line(1);
        actions.set_max_children_per_line(3);
        actions.set_column_spacing(8);
        actions.set_row_spacing(8);
        let local_view = local_view.expect("local conflict view");
        let copy = gtk::Button::with_label("Copy local panel text");
        let copy_view = local_view.clone();
        let label = info.clone();
        copy.connect_clicked(move |button| {
            let buffer = copy_view.buffer();
            button.clipboard().set_text(&buffer.text(&buffer.start_iter(), &buffer.end_iter(), true));
            label.set_text("Local panel text copied to the clipboard. The main editor is unchanged.");
        });
        let save_copy = gtk::Button::with_label("Save panel text as a copy…");
        let save_view = local_view.clone();
        let tx = self.conflict_sender.clone();
        let source_path = path.to_path_buf();
        let original = local.to_string();
        let parent = window.clone();
        save_copy.connect_clicked(move |_| {
            let dialog = gtk::FileDialog::builder().title("Save Recovery Copy")
                .initial_name("recovery-copy.md").modal(true).build();
            let tx = tx.clone();
            let path = source_path.clone();
            let original_local = original.clone();
            let buffer = save_view.buffer();
            let content = buffer.text(&buffer.start_iter(), &buffer.end_iter(), true).to_string();
            dialog.save(Some(&parent), gtk::gio::Cancellable::NONE, move |result| {
                if let Ok(file) = result {
                    if let Some(output) = file.path() {
                        let _ = tx.send(AppMsg::SaveConflictCopy { path, original_local, content, output });
                    }
                }
            });
        });
        actions.insert(&save_copy, -1);
        if let Some(disk) = disk {
            let load = gtk::Button::with_label("Discard local & load disk");
            load.add_css_class("destructive-action");
            let tx = self.conflict_sender.clone();
            let load_path = path.to_path_buf();
            let original_local = local.to_string();
            let load_disk = disk.to_string();
            let weak = window.downgrade();
            load.connect_clicked(move |_| {
                let Some(parent) = weak.upgrade() else { return; };
                let confirm = gtk::Window::builder().title("Discard local changes?")
                    .transient_for(&parent).modal(true).default_width(360).build();
                let box_ = gtk::Box::new(gtk::Orientation::Vertical, 12);
                box_.set_margin_top(16); box_.set_margin_bottom(16);
                box_.set_margin_start(16); box_.set_margin_end(16);
                let message = gtk::Label::new(Some("Local changes in the editor and text edited in this dialog will be discarded. Save a copy first if needed."));
                message.set_wrap(true);
                message.set_xalign(0.0);
                box_.append(&message);
                let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
                buttons.set_halign(gtk::Align::End);
                let cancel = gtk::Button::with_label("Cancel");
                let weak_confirm = confirm.downgrade();
                cancel.connect_clicked(move |_| { if let Some(confirm) = weak_confirm.upgrade() { confirm.close(); } });
                let discard = gtk::Button::with_label("Discard & load disk");
                discard.add_css_class("destructive-action");
                let tx = tx.clone();
                let path = load_path.clone();
                let local = original_local.clone();
                let disk = load_disk.clone();
                let weak_confirm = confirm.downgrade();
                let weak_parent = parent.downgrade();
                discard.connect_clicked(move |_| {
                    let _ = tx.send(AppMsg::ResolveConflict { path: path.clone(), original_local: local.clone(), disk: disk.clone(), merged: None });
                    if let Some(confirm) = weak_confirm.upgrade() { confirm.close(); }
                    if let Some(parent) = weak_parent.upgrade() { parent.close(); }
                });
                buttons.append(&cancel); buttons.append(&discard); box_.append(&buttons);
                confirm.set_child(Some(&box_));
                confirm.present(); cancel.grab_focus();
            });
            actions.insert(&load, -1);
            let merge = gtk::Button::with_label("Use edited local text");
            let tx = self.conflict_sender.clone();
            let path = path.to_path_buf();
            let original_local = local.to_string();
            let disk = disk.to_string();
            let view = local_view.clone();
            let weak = window.downgrade();
            merge.connect_clicked(move |_| {
                let buffer = view.buffer();
                let merged = buffer.text(&buffer.start_iter(), &buffer.end_iter(), true).to_string();
                let _ = tx.send(AppMsg::ResolveConflict { path: path.clone(), original_local: original_local.clone(), disk: disk.clone(), merged: Some(merged) });
                if let Some(window) = weak.upgrade() { window.close(); }
            });
            actions.insert(&merge, -1);
        }
        let close = gtk::Button::with_label("Back to editor");
        let weak = window.downgrade();
        close.connect_clicked(move |_| { if let Some(window) = weak.upgrade() { window.close(); } });
        actions.insert(&copy, -1);
        actions.insert(&close, -1);
        content.append(&actions);
        window.set_child(Some(&content));
        window.present();
        self.conflict_window = Some(window);
    }

    /// Do not overwrite a document that changed (or vanished) since this editor loaded it.
    fn checked_document_write(&mut self, path: &Path, text: &str) -> bool {
        let Some(baseline) = self.disk_baselines.get(path) else {
            self.notify_toast("Save cancelled: the original file version is unavailable. Copy your changes before reloading.");
            return false;
        };
        self.mark_internal_write();
        match loom_core::storage::write_if_unchanged(path, baseline, text) {
            Ok(false) => {
                let disk = read_text_file(path);
                self.show_save_conflict(path, text, disk.as_deref().ok());
                self.notify_toast("File changed outside Loom; save cancelled.");
                false
            }
            Ok(true) => {
                self.disk_baselines.insert(path.to_path_buf(), text.to_string());
                true
            }
            Err(err) => {
                self.notify_toast(&format!("Could not save file: {err}"));
                false
            }
        }
    }

    fn conflict_local_text(&self, path: &Path) -> Option<String> {
        if self.scrivenings_dirty.contains_key(path) {
            return self.scrivenings.slot_by_path(path).map(|slot| slot.editor.current_text());
        }
        if self.split_dirty && self.split_file.as_deref() == Some(path) {
            return Some(self.split_editor.current_text());
        }
        if self.is_dirty && self.active_file.as_deref() == Some(path) {
            return Some(self.editor.current_text());
        }
        None
    }

    fn flush_all_pending_saves(&mut self, sender: &ComponentSender<Self>) -> bool {
        let mut ok = true;

        if !self.scrivenings_dirty.is_empty() {
            let dirty_paths: Vec<PathBuf> = self.scrivenings_dirty.keys().cloned().collect();
            for path in dirty_paths {
                if !self.flush_scrivenings_scene(&path, sender) {
                    ok = false;
                }
            }
        }

        if self.split_dirty && !self.flush_split_document() {
            ok = false;
        }

        if self.is_dirty {
            if let Some(path) = self.active_file.clone() {
                let text = self.editor.current_text();
                if self.checked_document_write(&path, &text) {
                    if let Some(vault) = &mut self.vault {
                        vault.update_entry_from_content(&path, &text);
                        vault.save_daily_progress();
                    }
                    self.apply_active_metadata_from_vault(&path, sender);
                    self.sync_binder_item_meta_for(&path);
                    self.is_dirty = false;
                } else {
                    ok = false;
                }
            } else {
                self.is_dirty = false;
            }
        }

        ok
    }

    fn flush_split_document(&mut self) -> bool {
        if !self.split_dirty {
            return true;
        }
        let Some(split_path) = self.split_file.clone() else {
            self.split_dirty = false;
            return true;
        };

        let text = self.split_editor.current_text();
        if !self.checked_document_write(&split_path, &text) { return false; }
        if let Some(vault) = &mut self.vault {
            vault.update_entry_from_content(&split_path, &text);
            vault.save_daily_progress();
        }
        self.split_dirty = false;
        self.sync_binder_item_meta_for(&split_path);
        self.rebuild_backlinks_and_tags();
        true
    }

    fn flush_scrivenings_scene(&mut self, path: &Path, sender: &ComponentSender<Self>) -> bool {
        let Some(slot) = self.scrivenings.slot_by_path(path) else {
            self.notify_toast("Unsaved scene is unavailable; save cancelled.");
            return false;
        };
        let text = slot.editor.current_text();
        if !self.checked_document_write(path, &text) { return false; }
        if let Some(vault) = &mut self.vault {
            vault.update_entry_from_content(path, &text);
            vault.save_daily_progress();
        }
        self.scrivenings_dirty.remove(path);
        self.sync_binder_item_meta_for(path);
        if self.active_file.as_deref() == Some(path) {
            self.apply_active_metadata_from_vault(path, sender);
        }
        true
    }

    fn mutate_active_frontmatter<F>(&mut self, sender: &ComponentSender<Self>, mutator: F)
    where
        F: FnOnce(&mut loom_core::DocumentFrontmatter),
    {
        let Some(active_path) = self.active_file.clone() else {
            return;
        };
        let Some(current_raw) = self.active_document_live_text() else {
            return;
        };

        match update_frontmatter_in_raw(&current_raw, mutator) {
            Ok(updated_raw) => {
                if self.scrivenings_chapter.is_some() {
                    if let Some(slot) = self.scrivenings.slot_by_path(&active_path) {
                        slot.editor.sync_text_preserving_cursor(&updated_raw);
                    }
                    let next_rev = self
                        .scrivenings_dirty
                        .get(&active_path)
                        .copied()
                        .unwrap_or(0)
                        .wrapping_add(1);
                    self.scrivenings_dirty.insert(active_path.clone(), next_rev);
                    let tx = sender.input_sender().clone();
                    let p = active_path.clone();
                    glib::timeout_add_local_once(Duration::from_secs(2), move || {
                        let _ = tx.send(AppMsg::ScriveningsAutoSaveTick {
                            path: p,
                            rev: next_rev,
                        });
                    });
                } else {
                    self.editor.sync_text_preserving_cursor(&updated_raw);
                    self.is_dirty = true;
                    self.edit_revision = self.edit_revision.wrapping_add(1);
                    let rev = self.edit_revision;
                    let tx = sender.input_sender().clone();
                    glib::timeout_add_local_once(Duration::from_secs(2), move || {
                        let _ = tx.send(AppMsg::AutoSaveTick(rev));
                    });
                }

                if let Some(vault) = &mut self.vault {
                    vault.update_entry_from_content(&active_path, &updated_raw);
                }
                self.apply_active_metadata_from_vault(&active_path, sender);
                self.sync_binder_item_meta_for(&active_path);
            }
            Err(err) => {
                tracing::warn!("YAML frontmatter syntax error prevents live sync: {err}");
            }
        }
    }
}

fn popdown_parent_popover(widget: &impl IsA<gtk::Widget>) {
    if let Some(pop) = widget
        .ancestor(gtk::Popover::static_type())
        .and_then(|w| w.downcast::<gtk::Popover>().ok())
    {
        pop.popdown();
    }
}

fn confirm_trash(window: &adw::ApplicationWindow, title: &str, description: &str, action_label: &str, message: AppMsg, sender: &ComponentSender<App>) {
    let dialog = gtk::Window::builder().title(title).transient_for(window).modal(true).default_width(380).build();
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.set_margin_top(18);
    content.set_margin_bottom(18);
    content.set_margin_start(18);
    content.set_margin_end(18);
    let label = gtk::Label::new(Some(description));
    label.set_wrap(true);
    label.set_halign(gtk::Align::Start);
    content.append(&label);
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    actions.set_halign(gtk::Align::End);
    let cancel = gtk::Button::with_label("Cancel");
    let weak = dialog.downgrade();
    cancel.connect_clicked(move |_| { if let Some(dialog) = weak.upgrade() { dialog.close(); } });
    let delete = gtk::Button::with_label(action_label);
    delete.add_css_class("destructive-action");
    let weak = dialog.downgrade();
    let tx = sender.input_sender().clone();
    delete.connect_clicked(move |_| {
        let _ = tx.send(message.clone());
        if let Some(dialog) = weak.upgrade() { dialog.close(); }
    });
    let keys = gtk::EventControllerKey::new();
    let weak = dialog.downgrade();
    keys.connect_key_pressed(move |_, key, _, _| {
        if key == gtk::gdk::Key::Escape {
            if let Some(dialog) = weak.upgrade() { dialog.close(); }
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    dialog.add_controller(keys);
    actions.append(&cancel);
    actions.append(&delete);
    content.append(&actions);
    dialog.set_child(Some(&content));
    dialog.present();
    cancel.grab_focus();
}

fn build_lore_popover<F>(on_submit: F) -> gtk::Popover
where
    F: Fn(String, String) + 'static,
{
    let popover = gtk::Popover::new();
    let container = gtk::Box::new(gtk::Orientation::Vertical, 8);
    container.set_margin_top(12);
    container.set_margin_bottom(12);
    container.set_margin_start(12);
    container.set_margin_end(12);
    container.set_width_request(282);

    let header = gtk::Label::new(Some("CATATAN DUNIA CERITA"));
    header.set_halign(gtk::Align::Start);
    header.add_css_class("section-heading");
    container.append(&header);

    let cat_lbl = gtk::Label::new(Some("Kategori"));
    cat_lbl.set_halign(gtk::Align::Start);
    cat_lbl.add_css_class("frontmatter-prop-key");
    container.append(&cat_lbl);

    let seg_box = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    seg_box.set_homogeneous(true);
    seg_box.add_css_class("linked");

    let btn_char = gtk::Button::with_label("Characters");
    btn_char.add_css_class("studio-segment-active");
    let btn_loc = gtk::Button::with_label("Locations");
    let btn_lore = gtk::Button::with_label("Lore");

    seg_box.append(&btn_char);
    seg_box.append(&btn_loc);
    seg_box.append(&btn_lore);
    container.append(&seg_box);

    let group_entry = gtk::Entry::new();
    group_entry.set_placeholder_text(Some("Characters / Locations / Lore / Factions"));
    group_entry.set_text("Characters");
    container.append(&group_entry);

    {
        let ge = group_entry.clone();
        let bc = btn_char.clone();
        let bl = btn_loc.clone();
        let br = btn_lore.clone();
        btn_char.connect_clicked(move |_| {
            ge.set_text("Characters");
            bc.add_css_class("studio-segment-active");
            bl.remove_css_class("studio-segment-active");
            br.remove_css_class("studio-segment-active");
        });
    }
    {
        let ge = group_entry.clone();
        let bc = btn_char.clone();
        let bl = btn_loc.clone();
        let br = btn_lore.clone();
        btn_loc.connect_clicked(move |_| {
            ge.set_text("Locations");
            bl.add_css_class("studio-segment-active");
            bc.remove_css_class("studio-segment-active");
            br.remove_css_class("studio-segment-active");
        });
    }
    {
        let ge = group_entry.clone();
        let bc = btn_char.clone();
        let bl = btn_loc.clone();
        let br = btn_lore.clone();
        btn_lore.connect_clicked(move |_| {
            ge.set_text("Lore");
            br.add_css_class("studio-segment-active");
            bc.remove_css_class("studio-segment-active");
            bl.remove_css_class("studio-segment-active");
        });
    }

    let title_lbl = gtk::Label::new(Some("Entity name / Note title"));
    title_lbl.set_halign(gtk::Align::Start);
    title_lbl.add_css_class("frontmatter-prop-key");
    container.append(&title_lbl);

    let title_entry = gtk::Entry::new();
    title_entry.set_placeholder_text(Some("e.g. Alex or Mist Harbor"));
    container.append(&title_entry);

    let create_btn = gtk::Button::with_label("Create Worldbuilding Note");
    create_btn.add_css_class("suggested-action");
    create_btn.set_margin_top(2);

    let on_submit = std::rc::Rc::new(on_submit);

    {
        let popover_weak = popover.downgrade();
        let group_entry = group_entry.clone();
        let title_entry = title_entry.clone();
        let on_submit = on_submit.clone();
        create_btn.connect_clicked(move |_| {
            let title = title_entry.text().to_string();
            if !title.trim().is_empty() {
                let group = group_entry.text().to_string();
                on_submit(group, title);
                title_entry.set_text("");
                if let Some(pop) = popover_weak.upgrade() {
                    pop.popdown();
                }
            }
        });
    }

    {
        let create_btn = create_btn.clone();
        title_entry.connect_activate(move |_| {
            create_btn.emit_clicked();
        });
    }

    container.append(&create_btn);
    popover.set_child(Some(&container));
    popover
}

fn build_snapshot_popover(sender: &ComponentSender<App>) -> gtk::Popover {
    let popover = gtk::Popover::new();
    let vbox = gtk::Box::new(gtk::Orientation::Vertical, 8);
    vbox.set_margin_top(10);
    vbox.set_margin_bottom(10);
    vbox.set_margin_start(10);
    vbox.set_margin_end(10);
    vbox.set_width_request(235);

    let entry = gtk::Entry::new();
    entry.set_placeholder_text(Some("Snapshot label (e.g. Before climax revision)"));

    let btn = gtk::Button::with_label("Save Local Snapshot");
    btn.add_css_class("suggested-action");

    {
        let tx = sender.input_sender().clone();
        let pop_weak = popover.downgrade();
        let entry_cl = entry.clone();
        btn.connect_clicked(move |_| {
            let text = entry_cl.text().to_string();
            let opt = if text.trim().is_empty() {
                None
            } else {
                Some(text)
            };
            let _ = tx.send(AppMsg::TakeSnapshot(opt));
            entry_cl.set_text("");
            if let Some(p) = pop_weak.upgrade() {
                p.popdown();
            }
        });
    }

    {
        let btn_cl = btn.clone();
        entry.connect_activate(move |_| {
            btn_cl.emit_clicked();
        });
    }

    vbox.append(&entry);
    vbox.append(&btn);
    popover.set_child(Some(&vbox));
    popover
}

fn build_targets_popover(sender: &ComponentSender<App>) -> gtk::Popover {
    let popover = gtk::Popover::new();
    let vbox = gtk::Box::new(gtk::Orientation::Vertical, 8);
    vbox.set_margin_top(10);
    vbox.set_margin_bottom(10);
    vbox.set_margin_start(10);
    vbox.set_margin_end(10);
    vbox.set_width_request(220);

    let daily_lbl = gtk::Label::new(Some("Daily target (words):"));
    daily_lbl.set_halign(gtk::Align::Start);
    let daily_entry = gtk::Entry::new();
    daily_entry.set_text("1000");

    let novel_lbl = gtk::Label::new(Some("Manuscript target (words):"));
    novel_lbl.set_halign(gtk::Align::Start);
    let novel_entry = gtk::Entry::new();
    novel_entry.set_text("80000");

    let save_btn = gtk::Button::with_label("Save Targets");
    save_btn.add_css_class("suggested-action");

    {
        let tx = sender.input_sender().clone();
        let pop_weak = popover.downgrade();
        let daily_entry = daily_entry.clone();
        let novel_entry = novel_entry.clone();
        save_btn.connect_clicked(move |_| {
            let daily = daily_entry
                .text()
                .trim()
                .parse::<usize>()
                .unwrap_or(1_000);
            let novel = novel_entry
                .text()
                .trim()
                .parse::<usize>()
                .unwrap_or(80_000);
            let _ = tx.send(AppMsg::UpdateTargets {
                daily_words: daily,
                manuscript_words: novel,
            });
            if let Some(p) = pop_weak.upgrade() {
                p.popdown();
            }
        });
    }

    vbox.append(&daily_lbl);
    vbox.append(&daily_entry);
    vbox.append(&novel_lbl);
    vbox.append(&novel_entry);
    vbox.append(&save_btn);
    popover.set_child(Some(&vbox));
    popover
}

#[relm4::component(pub)]
impl SimpleComponent for App {
    type Init = Option<PathBuf>;
    type Input = AppMsg;
    type Output = ();

    view! {
        adw::ApplicationWindow {
            set_title: Some("Loom"),
            set_default_size: (1380, 850),
            #[watch]
            set_class_active: ("theme-sepia", model.theme == AppTheme::Sepia),

            #[local_ref]
            toast_overlay -> adw::ToastOverlay {
                #[wrap(Some)]
                set_child = &adw::ToolbarView {
                    #[watch]
                    set_reveal_top_bars: !model.distraction_free,

                    add_top_bar = &adw::HeaderBar {
                        set_show_start_title_buttons: true,
                        set_show_end_title_buttons: true,
                        add_css_class: "flat",
                        add_css_class: "loom-topbar",

                        #[wrap(Some)]
                        set_title_widget = &gtk::Label {
                            #[watch]
                            set_label: &model.topbar_breadcrumb(),
                            set_ellipsize: gtk::pango::EllipsizeMode::End,
                            set_max_width_chars: 48,
                            add_css_class: "topbar-breadcrumb",
                        },

                        // Left: Binder toggle + Vault menu + Quick Switcher + Editor/Corkboard segment
                        pack_start = &gtk::Button {
                            add_css_class: "topbar-control",
                            #[watch]
                            set_visible: model.vault.is_some(),
                            set_icon_name: "sidebar-show-symbolic",
                            add_css_class: "flat",
                            set_tooltip_text: Some("Show / hide Binder (Ctrl+\\)"),
                            #[watch]
                            set_class_active: ("toolbar-toggle-active", model.show_binder),
                            connect_clicked => AppMsg::ToggleBinder,
                        },

                        pack_start = &gtk::MenuButton {
                            add_css_class: "topbar-control",
                            set_icon_name: "folder-open-symbolic",
                            add_css_class: "flat",
                            set_tooltip_text: Some("Project & Vault"),

                            #[wrap(Some)]
                            set_popover = &gtk::Popover {
                                add_css_class: "vault-popover",
                                #[wrap(Some)]
                                set_child = &gtk::ScrolledWindow {
                                    set_hscrollbar_policy: gtk::PolicyType::Never,
                                    set_vscrollbar_policy: gtk::PolicyType::Automatic,
                                    set_propagate_natural_height: true,
                                    set_propagate_natural_width: true,
                                    set_min_content_height: 160,
                                    set_max_content_height: 400,

                                    #[wrap(Some)]
                                    set_child = &gtk::Box {
                                        set_orientation: gtk::Orientation::Vertical,
                                        set_spacing: 8,
                                        set_margin_top: 10,
                                        set_margin_bottom: 10,
                                        set_margin_start: 8,
                                        set_margin_end: 8,
                                        set_width_request: 260,

                                        // Active Vault Identity Summary Card
                                    gtk::Box {
                                        #[watch]
                                        set_visible: model.vault.is_some(),
                                        set_orientation: gtk::Orientation::Vertical,
                                        set_spacing: 4,
                                        add_css_class: "vault-summary-card",

                                        gtk::Label {
                                            #[watch]
                                            set_label: model.locale.tr("PROYEK AKTIF", "ACTIVE PROJECT"),
                                            set_halign: gtk::Align::Start,
                                            add_css_class: "section-heading",
                                        },

                                        gtk::Label {
                                            #[watch]
                                            set_label: model.vault.as_ref().map(|v| v.config.book.title.as_str()).unwrap_or(""),
                                            set_halign: gtk::Align::Start,
                                            set_wrap: true,
                                            add_css_class: "binder-project-title",
                                        },

                                        gtk::Label {
                                            #[watch]
                                            set_label: &model.vault_author_line(),
                                            set_halign: gtk::Align::Start,
                                            set_ellipsize: gtk::pango::EllipsizeMode::End,
                                            add_css_class: "studio-mode-sub",
                                        },

                                        gtk::Label {
                                            #[watch]
                                            set_label: &model.vault_stats_line(),
                                            set_halign: gtk::Align::Start,
                                            set_wrap: true,
                                            set_max_width_chars: 28,
                                            add_css_class: "inspector-stat-inline",
                                        },

                                        gtk::Box {
                                            set_orientation: gtk::Orientation::Horizontal,
                                            set_spacing: 6,
                                            set_margin_top: 2,

                                            gtk::Image {
                                                set_icon_name: Some("folder-symbolic"),
                                                set_pixel_size: 12,
                                                set_opacity: 0.55,
                                            },
                                            gtk::Label {
                                                #[watch]
                                                set_label: &model.vault_short_path(),
                                                set_hexpand: true,
                                                set_halign: gtk::Align::Start,
                                                set_ellipsize: gtk::pango::EllipsizeMode::Middle,
                                                set_max_width_chars: 25,
                                                add_css_class: "vault-path-label",
                                            },
                                        },
                                    },

                                    // Active Vault Actions
                                    gtk::Box {
                                        #[watch]
                                        set_visible: model.vault.is_some(),
                                        set_orientation: gtk::Orientation::Vertical,
                                        set_spacing: 2,

                                        gtk::Button {
                                            add_css_class: "flat",
                                            add_css_class: "menu-action-row",
                                            connect_clicked[sender] => move |btn| {
                                                popdown_parent_popover(btn);
                                                sender.input(AppMsg::OpenProjectSettingsDialog);
                                            },

                                            #[wrap(Some)]
                                            set_child = &gtk::Box {
                                                set_orientation: gtk::Orientation::Horizontal,
                                                set_spacing: 10,

                                                gtk::Image {
                                                    set_icon_name: Some("emblem-system-symbolic"),
                                                    set_pixel_size: 15,
                                                    set_opacity: 0.72,
                                                },
                                                gtk::Label {
                                                    #[watch]
                                                    set_label: model.locale.tr("Pengaturan Buku & Target…", "Project & Book Settings…"),
                                                    set_hexpand: true,
                                                    set_halign: gtk::Align::Start,
                                                    set_wrap: true,
                                                    set_max_width_chars: 24,
                                                },
                                            },
                                        },

                                        gtk::Button {
                                            add_css_class: "flat",
                                            add_css_class: "menu-action-row",
                                            connect_clicked[sender] => move |btn| {
                                                popdown_parent_popover(btn);
                                                sender.input(AppMsg::ReloadVault);
                                            },

                                            #[wrap(Some)]
                                            set_child = &gtk::Box {
                                                set_orientation: gtk::Orientation::Horizontal,
                                                set_spacing: 10,

                                                gtk::Image {
                                                    set_icon_name: Some("view-refresh-symbolic"),
                                                    set_pixel_size: 15,
                                                    set_opacity: 0.72,
                                                },
                                                gtk::Label {
                                                    #[watch]
                                                    set_label: model.locale.tr("Segarkan Berkas & Indeks SQLite", "Reload Vault & SQLite Index"),
                                                    set_hexpand: true,
                                                    set_halign: gtk::Align::Start,
                                                    set_wrap: true,
                                                    set_max_width_chars: 24,
                                                },
                                            },
                                        },
                                    },

                                    gtk::Separator {
                                        #[watch]
                                        set_visible: model.vault.is_some(),
                                        set_orientation: gtk::Orientation::Horizontal,
                                    },

                                    // Global Vault Switch / Creation Actions
                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Vertical,
                                        set_spacing: 2,

                                        gtk::Button {
                                            add_css_class: "flat",
                                            add_css_class: "menu-action-row",
                                            connect_clicked[sender] => move |btn| {
                                                popdown_parent_popover(btn);
                                                sender.input(AppMsg::RequestOpenVaultDialog);
                                            },

                                            #[wrap(Some)]
                                            set_child = &gtk::Box {
                                                set_orientation: gtk::Orientation::Horizontal,
                                                set_spacing: 10,

                                                gtk::Image {
                                                    set_icon_name: Some("folder-open-symbolic"),
                                                    set_pixel_size: 15,
                                                    set_opacity: 0.72,
                                                },
                                                gtk::Label {
                                                    #[watch]
                                                    set_label: model.locale.tr("Buka Folder Vault…", "Open Vault Folder…"),
                                                    set_hexpand: true,
                                                    set_halign: gtk::Align::Start,
                                                    set_wrap: true,
                                                    set_max_width_chars: 24,
                                                },
                                                gtk::Label {
                                                    set_label: "Ctrl+O",
                                                    add_css_class: "kbd-pill",
                                                },
                                            },
                                        },

                                        gtk::Button {
                                            add_css_class: "flat",
                                            add_css_class: "menu-action-row",
                                            connect_clicked[sender] => move |btn| {
                                                popdown_parent_popover(btn);
                                                sender.input(AppMsg::RequestInitVaultDialog);
                                            },

                                            #[wrap(Some)]
                                            set_child = &gtk::Box {
                                                set_orientation: gtk::Orientation::Horizontal,
                                                set_spacing: 10,

                                                gtk::Image {
                                                    set_icon_name: Some("folder-new-symbolic"),
                                                    set_pixel_size: 15,
                                                    set_opacity: 0.72,
                                                },
                                                gtk::Label {
                                                    #[watch]
                                                    set_label: model.locale.tr("Buat Vault Proyek Baru…", "Create New Vault…"),
                                                    set_hexpand: true,
                                                    set_halign: gtk::Align::Start,
                                                    set_wrap: true,
                                                    set_max_width_chars: 24,
                                                },
                                            },
                                        },

                                        gtk::Button {
                                            #[watch]
                                            set_visible: model.sample_vault_path.is_some(),
                                            add_css_class: "flat",
                                            add_css_class: "menu-action-row",
                                            connect_clicked[sender] => move |btn| {
                                                popdown_parent_popover(btn);
                                                sender.input(AppMsg::OpenSampleVault);
                                            },

                                            #[wrap(Some)]
                                            set_child = &gtk::Box {
                                                set_orientation: gtk::Orientation::Horizontal,
                                                set_spacing: 10,

                                                gtk::Image {
                                                    set_icon_name: Some("accessories-dictionary-symbolic"),
                                                    set_pixel_size: 15,
                                                    set_opacity: 0.72,
                                                },
                                                gtk::Label {
                                                    #[watch]
                                                    set_label: model.locale.tr("Buka Contoh Novel", "Open Sample Novel"),
                                                    set_hexpand: true,
                                                    set_halign: gtk::Align::Start,
                                                    set_wrap: true,
                                                    set_max_width_chars: 24,
                                                },
                                            },
                                        },

                                        gtk::Button {
                                            #[watch]
                                            set_visible: model.vault.is_some(),
                                            add_css_class: "flat",
                                            add_css_class: "menu-action-row",
                                            connect_clicked[sender] => move |btn| {
                                                popdown_parent_popover(btn);
                                                sender.input(AppMsg::CloseVault);
                                            },

                                            #[wrap(Some)]
                                            set_child = &gtk::Box {
                                                set_orientation: gtk::Orientation::Horizontal,
                                                set_spacing: 10,

                                                gtk::Image {
                                                    set_icon_name: Some("go-home-symbolic"),
                                                    set_pixel_size: 15,
                                                    set_opacity: 0.72,
                                                },
                                                gtk::Label {
                                                    #[watch]
                                                    set_label: model.locale.tr("Tutup Vault (Ke Beranda)", "Close Vault (Back to Hub)"),
                                                    set_hexpand: true,
                                                    set_halign: gtk::Align::Start,
                                                    set_wrap: true,
                                                    set_max_width_chars: 24,
                                                },
                                            },
                                        },
                                    },
                                    },
                                },
                            },
                        },

                        pack_start = &gtk::MenuButton {
                            add_css_class: "topbar-control",
                            #[watch]
                            set_visible: model.vault.is_some(),
                            set_icon_name: "system-search-symbolic",
                            add_css_class: "flat",
                            set_tooltip_text: Some("Quick Switcher — Search scenes, characters, or #tags (Ctrl+K)"),
                            set_popover: Some(&quick_switcher_pop),
                        },

                        pack_start = &gtk::Box {
                            add_css_class: "topbar-control",
                            #[watch]
                            set_visible: model.vault.is_some(),
                            set_orientation: gtk::Orientation::Horizontal,
                            add_css_class: "linked",
                            set_margin_start: 4,

                            gtk::Button {
                                set_icon_name: "document-edit-symbolic",
                                set_tooltip_text: Some("Manuscript workspace"),
                                #[watch]
                                set_class_active: ("toolbar-toggle-active", !model.show_corkboard),
                                connect_clicked => AppMsg::ShowEditorView,
                            },

                            gtk::Button {
                                set_icon_name: "view-grid-symbolic",
                                set_tooltip_text: Some("Corkboard — Story cards (Ctrl+Shift+C)"),
                                #[watch]
                                set_class_active: ("toolbar-toggle-active", model.show_corkboard),
                                connect_clicked => AppMsg::ToggleCorkboard,
                            },
                        },

                        // Right: Inspector toggle + Export + Split View + Unified Studio & Typography (`Aa`)
                        pack_end = &gtk::Button {
                            add_css_class: "topbar-control",
                            #[watch]
                            set_visible: model.vault.is_some(),
                            set_icon_name: "sidebar-show-right-symbolic",
                            add_css_class: "flat",
                            set_tooltip_text: Some("Show / hide Inspector (Ctrl+Alt+I)"),
                            #[watch]
                            set_class_active: ("toolbar-toggle-active", model.show_inspector),
                            connect_clicked => AppMsg::ToggleInspector,
                        },

                        pack_end = &gtk::Button {
                            add_css_class: "topbar-control",
                            #[watch]
                            set_visible: model.vault.is_some(),
                            set_icon_name: "document-send-symbolic",
                            add_css_class: "flat",
                            set_tooltip_text: Some("Export book — EPUB, PDF, DOCX, Markdown (Ctrl+Shift+E)"),
                            connect_clicked => AppMsg::OpenCompilerDialog,
                        },

                        pack_end = &gtk::Button {
                            add_css_class: "topbar-control",
                            #[watch]
                            set_visible: model.vault.is_some(),
                            set_icon_name: "view-dual-symbolic",
                            add_css_class: "flat",
                            set_tooltip_text: Some("Split View — Reference panel (Ctrl+Shift+\\)"),
                            #[watch]
                            set_class_active: ("toolbar-toggle-active", model.show_split_view),
                            connect_clicked => AppMsg::ToggleSplitView,
                        },

                        pack_end = &gtk::MenuButton {
                            add_css_class: "topbar-control",
                            set_icon_name: "font-x-generic-symbolic",
                            add_css_class: "flat",
                            set_tooltip_text: Some("Appearance, typography & writing modes"),

                            #[wrap(Some)]
                            set_popover = &gtk::Popover {
                                #[wrap(Some)]
                                set_child = &gtk::ScrolledWindow {
                                    set_hscrollbar_policy: gtk::PolicyType::Never,
                                    set_vscrollbar_policy: gtk::PolicyType::Automatic,
                                    set_propagate_natural_height: true,
                                    set_propagate_natural_width: true,
                                    set_min_content_height: 220,
                                    set_max_content_height: 420,

                                    #[wrap(Some)]
                                    set_child = &gtk::Box {
                                        set_orientation: gtk::Orientation::Vertical,
                                        set_spacing: 8,
                                        set_margin_top: 10,
                                        set_margin_bottom: 12,
                                        set_margin_start: 12,
                                        set_margin_end: 14,
                                        set_width_request: 344,

                                        // 1. Paper / Theme Swatches
                                    gtk::Label {
                                        #[watch]
                                        set_label: model.locale.tr("TEMA KERTAS", "APPEARANCE"),
                                        set_halign: gtk::Align::Start,
                                        add_css_class: "section-heading",
                                    },

                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Horizontal,
                                        set_spacing: 6,
                                        set_homogeneous: true,

                                        gtk::Button {
                                            add_css_class: "flat",
                                            add_css_class: "paper-swatch-btn",
                                            #[watch]
                                            set_class_active: ("paper-swatch-active", model.theme == AppTheme::System),
                                            connect_clicked => AppMsg::SetTheme(AppTheme::System),

                                            #[wrap(Some)]
                                            set_child = &gtk::Box {
                                                set_orientation: gtk::Orientation::Horizontal,
                                                set_spacing: 6,
                                                set_halign: gtk::Align::Center,

                                                gtk::Box {
                                                    add_css_class: "swatch-dot",
                                                    add_css_class: "swatch-dot-auto",
                                                    set_valign: gtk::Align::Center,
                                                },
                                                gtk::Label {
                                                    #[watch]
                                                    set_label: model.locale.tr("Sistem", "Auto"),
                                                },
                                            },
                                        },

                                        gtk::Button {
                                            add_css_class: "flat",
                                            add_css_class: "paper-swatch-btn",
                                            #[watch]
                                            set_class_active: ("paper-swatch-active", model.theme == AppTheme::Light),
                                            connect_clicked => AppMsg::SetTheme(AppTheme::Light),

                                            #[wrap(Some)]
                                            set_child = &gtk::Box {
                                                set_orientation: gtk::Orientation::Horizontal,
                                                set_spacing: 6,
                                                set_halign: gtk::Align::Center,

                                                gtk::Box {
                                                    add_css_class: "swatch-dot",
                                                    add_css_class: "swatch-dot-light",
                                                    set_valign: gtk::Align::Center,
                                                },
                                                gtk::Label {
                                                    #[watch]
                                                    set_label: model.locale.tr("Terang", "Light"),
                                                },
                                            },
                                        },

                                        gtk::Button {
                                            add_css_class: "flat",
                                            add_css_class: "paper-swatch-btn",
                                            #[watch]
                                            set_class_active: ("paper-swatch-active", model.theme == AppTheme::Sepia),
                                            connect_clicked => AppMsg::SetTheme(AppTheme::Sepia),

                                            #[wrap(Some)]
                                            set_child = &gtk::Box {
                                                set_orientation: gtk::Orientation::Horizontal,
                                                set_spacing: 6,
                                                set_halign: gtk::Align::Center,

                                                gtk::Box {
                                                    add_css_class: "swatch-dot",
                                                    add_css_class: "swatch-dot-sepia",
                                                    set_valign: gtk::Align::Center,
                                                },
                                                gtk::Label {
                                                    set_label: "Sepia",
                                                },
                                            },
                                        },

                                        gtk::Button {
                                            add_css_class: "flat",
                                            add_css_class: "paper-swatch-btn",
                                            #[watch]
                                            set_class_active: ("paper-swatch-active", model.theme == AppTheme::Dark),
                                            connect_clicked => AppMsg::SetTheme(AppTheme::Dark),

                                            #[wrap(Some)]
                                            set_child = &gtk::Box {
                                                set_orientation: gtk::Orientation::Horizontal,
                                                set_spacing: 6,
                                                set_halign: gtk::Align::Center,

                                                gtk::Box {
                                                    add_css_class: "swatch-dot",
                                                    add_css_class: "swatch-dot-dark",
                                                    set_valign: gtk::Align::Center,
                                                },
                                                gtk::Label {
                                                    #[watch]
                                                    set_label: model.locale.tr("Gelap", "Dark"),
                                                },
                                            },
                                        },
                                    },

                                    // 2. Prose Typography Card (Every Row Clearly Labeled)
                                    gtk::Label {
                                        #[watch]
                                        set_label: model.locale.tr("TIPOGRAFI PROSA", "TYPOGRAPHY"),
                                        set_halign: gtk::Align::Start,
                                        set_margin_top: 2,
                                        add_css_class: "section-heading",
                                    },

                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Vertical,
                                        set_spacing: 8,
                                        add_css_class: "popover-surface-card",

                                        // Font Family
                                        gtk::Box {
                                            set_orientation: gtk::Orientation::Horizontal,
                                            set_homogeneous: true,
                                            add_css_class: "linked",

                                            gtk::Button {
                                                set_label: "Serif",
                                                #[watch]
                                                set_class_active: ("studio-segment-active", model.appearance.font_family == EditorFontFamily::Serif),
                                                connect_clicked => AppMsg::SetFontFamily(EditorFontFamily::Serif),
                                            },
                                            gtk::Button {
                                                set_label: "Sans",
                                                #[watch]
                                                set_class_active: ("studio-segment-active", model.appearance.font_family == EditorFontFamily::Sans),
                                                connect_clicked => AppMsg::SetFontFamily(EditorFontFamily::Sans),
                                            },
                                            gtk::Button {
                                                set_label: "Mono",
                                                #[watch]
                                                set_class_active: ("studio-segment-active", model.appearance.font_family == EditorFontFamily::Monospace),
                                                connect_clicked => AppMsg::SetFontFamily(EditorFontFamily::Monospace),
                                            },
                                        },

                                        // Row A: Font Size
                                        gtk::Box {
                                            set_orientation: gtk::Orientation::Horizontal,
                                            set_spacing: 8,

                                            gtk::Label {
                                                #[watch]
                                                set_label: model.locale.tr("Ukuran Huruf", "Font Size"),
                                                set_hexpand: true,
                                                set_halign: gtk::Align::Start,
                                                add_css_class: "studio-prop-label",
                                            },

                                            gtk::Box {
                                                set_orientation: gtk::Orientation::Horizontal,
                                                add_css_class: "linked",

                                                gtk::Button {
                                                    set_label: "−",
                                                    connect_clicked => AppMsg::AdjustFontSize(-1),
                                                },
                                                gtk::Button {
                                                    #[watch]
                                                    set_label: &format!("{} pt", model.appearance.font_size_pt),
                                                    set_sensitive: false,
                                                    add_css_class: "studio-stepper-val",
                                                },
                                                gtk::Button {
                                                    set_label: "+",
                                                    connect_clicked => AppMsg::AdjustFontSize(1),
                                                },
                                            },
                                        },

                                        // Row B: Column Width (Explicitly Labeled)
                                        gtk::Box {
                                            set_orientation: gtk::Orientation::Horizontal,
                                            set_spacing: 8,

                                            gtk::Label {
                                                #[watch]
                                                set_label: model.locale.tr("Lebar Kolom", "Column Width"),
                                                set_hexpand: true,
                                                set_halign: gtk::Align::Start,
                                                add_css_class: "studio-prop-label",
                                            },

                                            gtk::Box {
                                                set_orientation: gtk::Orientation::Horizontal,
                                                add_css_class: "linked",

                                                gtk::Button {
                                                    #[watch]
                                                    set_label: model.locale.tr("Sempit", "Narrow"),
                                                    #[watch]
                                                    set_class_active: ("studio-segment-active", model.appearance.max_line_width_px <= 640),
                                                    connect_clicked => AppMsg::SetMaxColumnWidth(620),
                                                },
                                                gtk::Button {
                                                    set_label: "Ideal",
                                                    #[watch]
                                                    set_class_active: ("studio-segment-active", model.appearance.max_line_width_px > 640 && model.appearance.max_line_width_px < 900),
                                                    connect_clicked => AppMsg::SetMaxColumnWidth(760),
                                                },
                                                gtk::Button {
                                                    #[watch]
                                                    set_label: model.locale.tr("Lebar", "Wide"),
                                                    #[watch]
                                                    set_class_active: ("studio-segment-active", model.appearance.max_line_width_px >= 900),
                                                    connect_clicked => AppMsg::SetMaxColumnWidth(940),
                                                },
                                            },
                                        },

                                        // Row C: Line Spacing (Explicitly Labeled)
                                        gtk::Box {
                                            set_orientation: gtk::Orientation::Horizontal,
                                            set_spacing: 8,

                                            gtk::Label {
                                                #[watch]
                                                set_label: model.locale.tr("Spasi Baris", "Line Spacing"),
                                                set_hexpand: true,
                                                set_halign: gtk::Align::Start,
                                                add_css_class: "studio-prop-label",
                                            },

                                            gtk::Box {
                                                set_orientation: gtk::Orientation::Horizontal,
                                                add_css_class: "linked",

                                                gtk::Button {
                                                    #[watch]
                                                    set_label: model.locale.tr("Rapat", "Compact"),
                                                    #[watch]
                                                    set_class_active: ("studio-segment-active", model.appearance.line_spacing_px <= 4),
                                                    connect_clicked => AppMsg::SetLineSpacing(3),
                                                },
                                                gtk::Button {
                                                    #[watch]
                                                    set_label: model.locale.tr("Nyaman", "Normal"),
                                                    #[watch]
                                                    set_class_active: ("studio-segment-active", model.appearance.line_spacing_px > 4 && model.appearance.line_spacing_px < 9),
                                                    connect_clicked => AppMsg::SetLineSpacing(6),
                                                },
                                                gtk::Button {
                                                    #[watch]
                                                    set_label: model.locale.tr("Lega", "Relaxed"),
                                                    #[watch]
                                                    set_class_active: ("studio-segment-active", model.appearance.line_spacing_px >= 9),
                                                    connect_clicked => AppMsg::SetLineSpacing(10),
                                                },
                                            },
                                        },
                                    },

                                    // 3. Writing Modes Card (Icon + Title + Micro-Description + Shortcut + Pill State)
                                    gtk::Label {
                                        #[watch]
                                        set_label: model.locale.tr("MODE MENULIS", "WRITING MODES"),
                                        set_halign: gtk::Align::Start,
                                        set_margin_top: 2,
                                        add_css_class: "section-heading",
                                    },

                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Vertical,
                                        set_spacing: 3,
                                        add_css_class: "popover-surface-card",

                                        gtk::Button {
                                            add_css_class: "flat",
                                            add_css_class: "studio-mode-row",
                                            set_tooltip_text: Some("Read without editing (Ctrl+Shift+R)"),
                                            connect_clicked => AppMsg::ToggleReaderMode,
                                            gtk::Box {
                                                set_orientation: gtk::Orientation::Horizontal,
                                                set_spacing: 10,
                                                gtk::Image { set_icon_name: Some("document-open-symbolic"), set_pixel_size: 15, },
                                                gtk::Label { set_label: "Reader Mode", set_hexpand: true, set_halign: gtk::Align::Start, add_css_class: "studio-mode-title", },
                                                gtk::Label { set_label: "Ctrl+Shift+R", add_css_class: "kbd-pill", },
                                                gtk::Label { #[watch] set_label: if model.reader_mode { "ON" } else { "OFF" }, },
                                            },
                                        },

                                        // Mode 1: Hybrid Live-Preview
                                        gtk::Button {
                                            add_css_class: "flat",
                                            add_css_class: "studio-mode-row",
                                            connect_clicked => AppMsg::ToggleLivePreview,

                                            #[wrap(Some)]
                                            set_child = &gtk::Box {
                                                set_orientation: gtk::Orientation::Horizontal,
                                                set_spacing: 10,

                                                gtk::Image {
                                                    set_icon_name: Some("view-reveal-symbolic"),
                                                    set_pixel_size: 15,
                                                    set_opacity: 0.72,
                                                    set_valign: gtk::Align::Center,
                                                },

                                                gtk::Box {
                                                    set_orientation: gtk::Orientation::Vertical,
                                                    set_spacing: 1,
                                                    set_hexpand: true,

                                                    gtk::Box {
                                                        set_orientation: gtk::Orientation::Horizontal,
                                                        set_spacing: 6,
                                                        gtk::Label {
                                                            set_label: "Hybrid Live-Preview",
                                                            set_halign: gtk::Align::Start,
                                                            add_css_class: "studio-mode-title",
                                                        },
                                                        gtk::Label {
                                                            set_label: "Ctrl+M",
                                                            add_css_class: "kbd-pill",
                                                        },
                                                    },

                                                    gtk::Label {
                                                        #[watch]
                                                        set_label: model.locale.tr(
                                                            "Sembunyikan markah Markdown di luar kursor",
                                                            "Hide Markdown markers outside active line",
                                                        ),
                                                        set_halign: gtk::Align::Start,
                                                        add_css_class: "studio-mode-sub",
                                                    },
                                                },

                                                gtk::Label {
                                                    #[watch]
                                                    set_label: if model.live_preview { "ON" } else { "OFF" },
                                                    set_valign: gtk::Align::Center,
                                                    #[watch]
                                                    set_class_active: ("studio-badge-on", model.live_preview),
                                                    #[watch]
                                                    set_class_active: ("studio-badge-off", !model.live_preview),
                                                },
                                            },
                                        },

                                        // Mode 2: Paragraph Focus
                                        gtk::Button {
                                            add_css_class: "flat",
                                            add_css_class: "studio-mode-row",
                                            connect_clicked => AppMsg::ToggleFocusMode,

                                            #[wrap(Some)]
                                            set_child = &gtk::Box {
                                                set_orientation: gtk::Orientation::Horizontal,
                                                set_spacing: 10,

                                                gtk::Image {
                                                    set_icon_name: Some("find-location-symbolic"),
                                                    set_pixel_size: 15,
                                                    set_opacity: 0.72,
                                                    set_valign: gtk::Align::Center,
                                                },

                                                gtk::Box {
                                                    set_orientation: gtk::Orientation::Vertical,
                                                    set_spacing: 1,
                                                    set_hexpand: true,

                                                    gtk::Box {
                                                        set_orientation: gtk::Orientation::Horizontal,
                                                        set_spacing: 6,
                                                        gtk::Label {
                                                            #[watch]
                                                            set_label: model.locale.tr("Fokus Paragraf", "Paragraph Focus"),
                                                            set_halign: gtk::Align::Start,
                                                            add_css_class: "studio-mode-title",
                                                        },
                                                        gtk::Label {
                                                            set_label: "Ctrl+Shift+F",
                                                            add_css_class: "kbd-pill",
                                                        },
                                                    },

                                                    gtk::Label {
                                                        #[watch]
                                                        set_label: model.locale.tr(
                                                            "Redupkan paragraf selain yang sedang diketik",
                                                            "Dim surrounding paragraphs while drafting",
                                                        ),
                                                        set_halign: gtk::Align::Start,
                                                        add_css_class: "studio-mode-sub",
                                                    },
                                                },

                                                gtk::Label {
                                                    #[watch]
                                                    set_label: if model.focus_mode { "ON" } else { "OFF" },
                                                    set_valign: gtk::Align::Center,
                                                    #[watch]
                                                    set_class_active: ("studio-badge-on", model.focus_mode),
                                                    #[watch]
                                                    set_class_active: ("studio-badge-off", !model.focus_mode),
                                                },
                                            },
                                        },

                                        // Mode 3: Typewriter Scroll
                                        gtk::Button {
                                            add_css_class: "flat",
                                            add_css_class: "studio-mode-row",
                                            connect_clicked => AppMsg::ToggleTypewriterMode,

                                            #[wrap(Some)]
                                            set_child = &gtk::Box {
                                                set_orientation: gtk::Orientation::Horizontal,
                                                set_spacing: 10,

                                                gtk::Image {
                                                    set_icon_name: Some("format-justify-center-symbolic"),
                                                    set_pixel_size: 15,
                                                    set_opacity: 0.72,
                                                    set_valign: gtk::Align::Center,
                                                },

                                                gtk::Box {
                                                    set_orientation: gtk::Orientation::Vertical,
                                                    set_spacing: 1,
                                                    set_hexpand: true,

                                                    gtk::Box {
                                                        set_orientation: gtk::Orientation::Horizontal,
                                                        set_spacing: 6,
                                                        gtk::Label {
                                                            set_label: "Typewriter Scroll",
                                                            set_halign: gtk::Align::Start,
                                                            add_css_class: "studio-mode-title",
                                                        },
                                                        gtk::Label {
                                                            set_label: "Ctrl+Shift+T",
                                                            add_css_class: "kbd-pill",
                                                        },
                                                    },

                                                    gtk::Label {
                                                        #[watch]
                                                        set_label: model.locale.tr(
                                                            "Jaga baris aktif tetap sejajar di tengah layar",
                                                            "Keep active typing line centered vertically",
                                                        ),
                                                        set_halign: gtk::Align::Start,
                                                        add_css_class: "studio-mode-sub",
                                                    },
                                                },

                                                gtk::Label {
                                                    #[watch]
                                                    set_label: if model.typewriter_mode { "ON" } else { "OFF" },
                                                    set_valign: gtk::Align::Center,
                                                    #[watch]
                                                    set_class_active: ("studio-badge-on", model.typewriter_mode),
                                                    #[watch]
                                                    set_class_active: ("studio-badge-off", !model.typewriter_mode),
                                                },
                                            },
                                        },

                                        // Mode 4: Zen Mode
                                        gtk::Button {
                                            add_css_class: "flat",
                                            add_css_class: "studio-mode-row",
                                            connect_clicked[sender] => move |btn| {
                                                popdown_parent_popover(btn);
                                                sender.input(AppMsg::ToggleDistractionFree);
                                            },

                                            #[wrap(Some)]
                                            set_child = &gtk::Box {
                                                set_orientation: gtk::Orientation::Horizontal,
                                                set_spacing: 10,

                                                gtk::Image {
                                                    set_icon_name: Some("fullscreen-symbolic"),
                                                    set_pixel_size: 15,
                                                    set_opacity: 0.72,
                                                    set_valign: gtk::Align::Center,
                                                },

                                                gtk::Box {
                                                    set_orientation: gtk::Orientation::Vertical,
                                                    set_spacing: 1,
                                                    set_hexpand: true,

                                                    gtk::Box {
                                                        set_orientation: gtk::Orientation::Horizontal,
                                                        set_spacing: 6,
                                                        gtk::Label {
                                                            #[watch]
                                                            set_label: model.locale.tr("Mode Zen", "Zen Mode"),
                                                            set_halign: gtk::Align::Start,
                                                            add_css_class: "studio-mode-title",
                                                        },
                                                        gtk::Label {
                                                            set_label: "Ctrl+Shift+D · F11",
                                                            add_css_class: "kbd-pill",
                                                        },
                                                    },

                                                    gtk::Label {
                                                        #[watch]
                                                        set_label: model.locale.tr(
                                                            "Sembunyikan TopBar & semua panel (Esc untuk keluar)",
                                                            "Hide TopBar & all panels (press Esc to exit)",
                                                        ),
                                                        set_halign: gtk::Align::Start,
                                                        add_css_class: "studio-mode-sub",
                                                    },
                                                },

                                                gtk::Label {
                                                    #[watch]
                                                    set_label: if model.distraction_free { "ON" } else { "OFF" },
                                                    set_valign: gtk::Align::Center,
                                                    #[watch]
                                                    set_class_active: ("studio-badge-on", model.distraction_free),
                                                    #[watch]
                                                    set_class_active: ("studio-badge-off", !model.distraction_free),
                                                },
                                            },
                                        },

                                        // Mode 5: Smart Typography
                                        gtk::Button {
                                            add_css_class: "flat",
                                            add_css_class: "studio-mode-row",
                                            connect_clicked => AppMsg::ToggleSmartTypography,

                                            #[wrap(Some)]
                                            set_child = &gtk::Box {
                                                set_orientation: gtk::Orientation::Horizontal,
                                                set_spacing: 10,

                                                gtk::Image {
                                                    set_icon_name: Some("font-x-generic-symbolic"),
                                                    set_pixel_size: 15,
                                                    set_opacity: 0.72,
                                                    set_valign: gtk::Align::Center,
                                                },

                                                gtk::Box {
                                                    set_orientation: gtk::Orientation::Vertical,
                                                    set_spacing: 1,
                                                    set_hexpand: true,

                                                    gtk::Label {
                                                        set_label: "Smart Typography",
                                                        set_halign: gtk::Align::Start,
                                                        add_css_class: "studio-mode-title",
                                                    },

                                                    gtk::Label {
                                                        #[watch]
                                                        set_label: model.locale.tr(
                                                            "Otomatis tanda pisah (—), elipsis (…) & kutip (“ ”)",
                                                            "Auto em-dash (—), ellipsis (…) & curly quotes (“ ”)",
                                                        ),
                                                        set_halign: gtk::Align::Start,
                                                        add_css_class: "studio-mode-sub",
                                                    },
                                                },

                                                gtk::Label {
                                                    #[watch]
                                                    set_label: if model.smart_typography { "ON" } else { "OFF" },
                                                    set_valign: gtk::Align::Center,
                                                    #[watch]
                                                    set_class_active: ("studio-badge-on", model.smart_typography),
                                                    #[watch]
                                                    set_class_active: ("studio-badge-off", !model.smart_typography),
                                                },
                                            },
                                        },
                                    },

                                    },
                                },
                            },
                        },
                    },

                    #[wrap(Some)]
                    set_content = &gtk::Overlay {
                        set_hexpand: true,
                        set_vexpand: true,

                        // Compact floating status, hidden in Zen Mode.
                        add_overlay = &gtk::Box {
                            #[watch]
                            set_visible: !model.distraction_free && model.vault.is_some(),
                            set_orientation: gtk::Orientation::Horizontal,
                            set_spacing: 7,
                            set_halign: gtk::Align::End,
                            set_valign: gtk::Align::End,
                            set_margin_end: 8,
                            set_margin_bottom: 8,
                            add_css_class: "loom-floatingbar",

                            gtk::Label {
                                #[watch]
                                set_visible: model.active_file.is_some() || model.scrivenings_chapter.is_some() || model.split_file.is_some(),
                                set_label: "●",
                                #[watch]
                                set_tooltip_text: Some(&model.save_state_label()),
                                add_css_class: "save-indicator",
                                #[watch]
                                set_class_active: ("save-indicator-dirty", model.has_any_dirty()),
                                #[watch]
                                set_class_active: ("save-indicator-saved", !model.has_any_dirty()),
                            },

                            gtk::Label {
                                #[watch]
                                set_visible: model.reader_mode,
                                set_label: "Reader · Read-only",
                                add_css_class: "statusbar-pill",
                            },

                            gtk::Label {
                                #[watch]
                                set_visible: !model.live_preview && !model.reader_mode,
                                set_label: "Source",
                                add_css_class: "statusbar-pill",
                            },

                            gtk::Label {
                                #[watch]
                                set_visible: model.focus_mode,
                                #[watch]
                                set_label: model.locale.tr("Fokus", "Focus"),
                                add_css_class: "statusbar-pill",
                            },

                            gtk::Label {
                                #[watch]
                                set_visible: model.typewriter_mode,
                                set_label: "Typewriter",
                                add_css_class: "statusbar-pill",
                            },

                            gtk::Label {
                                #[watch]
                                set_visible: model.active_file.is_some(),
                                #[watch]
                                set_label: &format!(
                                    "{} {}  ·  ~{} {}",
                                    format_count(model.active_stats.words, model.locale),
                                    model.locale.tr("words", "words"),
                                    model.active_stats.reading_minutes,
                                    model.locale.tr("mnt", "min"),
                                ),
                                add_css_class: "statusbar-metric",
                            },

                            gtk::Label {
                                #[watch]
                                set_visible: model.vault.is_some(),
                                #[watch]
                                set_label: &format!(
                                    "{} {}/{}  ·  {} {}",
                                    model.locale.tr("Hari ini", "Today"),
                                    format_count(model.daily_progress().words_today, model.locale),
                                    format_count(model.daily_progress().daily_goal, model.locale),
                                    model.locale.tr("Naskah", "Book"),
                                    format_count(model.manuscript_total_words(), model.locale),
                                ),
                                add_css_class: "statusbar-metric",
                            },
                        },

                        #[wrap(Some)]
                        set_child = &gtk::Box {
                            set_orientation: gtk::Orientation::Vertical,
                            set_hexpand: true,
                            set_vexpand: true,

                        // === 3-Column Calm Adaptive Workspace ===
                        gtk::Paned {
                            set_orientation: gtk::Orientation::Horizontal,
                            set_position: 262,
                            set_resize_start_child: false,
                            set_shrink_start_child: false,
                            set_hexpand: true,
                            set_vexpand: true,

                            // COLUMN 1: Left Sidebar — "The Binder"
                            #[wrap(Some)]
                            set_start_child = &gtk::Box {
                                #[watch]
                                set_visible: model.show_binder && !model.distraction_free && model.vault.is_some(),
                                set_orientation: gtk::Orientation::Vertical,
                                set_width_request: 254,
                                add_css_class: "binder-sidebar",

                                // Project Identity Card inside Binder
                                gtk::Box {
                                    set_orientation: gtk::Orientation::Vertical,
                                    set_spacing: 3,
                                    add_css_class: "binder-project-card",

                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Horizontal,
                                        set_spacing: 4,

                                        gtk::Label {
                                            #[watch]
                                            set_label: model.vault.as_ref().map(|v| v.config.book.title.as_str()).unwrap_or("Proyek"),
                                            set_hexpand: true,
                                            set_halign: gtk::Align::Start,
                                            set_ellipsize: gtk::pango::EllipsizeMode::End,
                                            add_css_class: "binder-project-title",
                                        },

                                        gtk::Button {
                                            set_icon_name: "emblem-system-symbolic",
                                            add_css_class: "flat",
                                            add_css_class: "compact-icon-btn",
                                            set_tooltip_text: Some("Project & Book Settings"),
                                            connect_clicked => AppMsg::OpenProjectSettingsDialog,
                                        },

                                        gtk::Button {
                                            set_icon_name: "view-refresh-symbolic",
                                            add_css_class: "flat",
                                            add_css_class: "compact-icon-btn",
                                            set_tooltip_text: Some("Reload vault & SQLite index"),
                                            connect_clicked => AppMsg::ReloadVault,
                                        },
                                    },

                                    gtk::Label {
                                        #[watch]
                                        set_label: &model.binder_project_subtitle(),
                                        set_halign: gtk::Align::Start,
                                        set_ellipsize: gtk::pango::EllipsizeMode::End,
                                        add_css_class: "binder-project-sub",
                                    },
                                },

                                gtk::ScrolledWindow {
                                    set_hscrollbar_policy: gtk::PolicyType::Never,
                                    set_vexpand: true,

                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Vertical,
                                        set_spacing: 6,
                                        set_margin_top: 4,
                                        set_margin_bottom: 18,
                                        set_margin_start: 10,
                                        set_margin_end: 10,

                                        // Section 1: Manuscript
                                        gtk::Box {
                                            set_orientation: gtk::Orientation::Horizontal,
                                            set_spacing: 4,
                                            set_margin_start: 4,

                                            gtk::Label {
                                                #[watch]
                                                set_label: model.locale.tr("NASKAH", "MANUSCRIPT"),
                                                set_hexpand: true,
                                                set_halign: gtk::Align::Start,
                                                add_css_class: "section-heading",
                                            },

                                            gtk::MenuButton {
                                                set_label: "Chapter +",
                                                add_css_class: "flat",
                                                set_tooltip_text: Some("Add a chapter at the end of the manuscript"),
                                                #[watch]
                                                set_sensitive: model.vault.is_some(),
                                                set_popover: Some(&new_chapter_popover),
                                            },
                                        },

                                        #[local_ref]
                                        manuscript_box -> gtk::Box {
                                            set_orientation: gtk::Orientation::Vertical,
                                            set_spacing: 1,
                                        },

                                        // Section 2: Worldbuilding
                                        gtk::Box {
                                            set_orientation: gtk::Orientation::Horizontal,
                                            set_spacing: 4,
                                            set_margin_top: 14,
                                            set_margin_start: 4,

                                            gtk::Label {
                                                #[watch]
                                                set_label: model.locale.tr("DUNIA CERITA", "WORLDBUILDING"),
                                                set_hexpand: true,
                                                set_halign: gtk::Align::Start,
                                                add_css_class: "section-heading",
                                            },

                                            gtk::MenuButton {
                                                set_icon_name: "list-add-symbolic",
                                                add_css_class: "flat",
                                                add_css_class: "compact-icon-btn",
                                                set_tooltip_text: Some("Add a character, location, or lore note"),
                                                #[watch]
                                                set_sensitive: model.vault.is_some(),
                                                set_popover: Some(&new_lore_popover),
                                            },
                                        },

                                        #[local_ref]
                                        worldbuilding_box -> gtk::Box {
                                            set_orientation: gtk::Orientation::Vertical,
                                            set_spacing: 1,
                                        },
                                    },
                                },

                                // Binder Footer: only visible when `.loom/trash/` actually has items!
                                gtk::Box {
                                    #[watch]
                                    set_visible: model.trash_count > 0,
                                    set_orientation: gtk::Orientation::Horizontal,
                                    set_margin_top: 4,
                                    set_margin_bottom: 8,
                                    set_margin_start: 10,
                                    set_margin_end: 10,

                                    gtk::MenuButton {
                                        add_css_class: "flat",
                                        set_hexpand: true,
                                        set_popover: Some(&trash_popover),

                                        #[wrap(Some)]
                                        set_child = &gtk::Box {
                                            set_orientation: gtk::Orientation::Horizontal,
                                            set_spacing: 6,
                                            set_halign: gtk::Align::Center,

                                            gtk::Image {
                                                set_icon_name: Some("user-trash-symbolic"),
                                                set_pixel_size: 13,
                                                set_opacity: 0.65,
                                            },
                                            gtk::Label {
                                                #[watch]
                                                set_label: &format!("Trash ({})", model.trash_count),
                                                add_css_class: "inspector-stat-label",
                                            },
                                        },
                                    },
                                },
                            },

                            // Inner Paned: Center Literary Canvas + Right Inspector
                            #[wrap(Some)]
                            set_end_child = &gtk::Paned {
                                set_orientation: gtk::Orientation::Horizontal,
                                set_position: 810,
                                set_resize_end_child: false,
                                set_shrink_end_child: false,
                                set_hexpand: true,
                                set_vexpand: true,

                                // COLUMN 2: Center Literary Canvas (with Optional Split View Reference Pane)
                                #[wrap(Some)]
                                set_start_child = &gtk::Paned {
                                    set_orientation: gtk::Orientation::Horizontal,
                                    set_position: 450,
                                    set_hexpand: true,
                                    set_vexpand: true,

                                    #[wrap(Some)]
                                    set_start_child = &gtk::Box {
                                        set_orientation: gtk::Orientation::Vertical,
                                        set_hexpand: true,
                                        set_vexpand: true,
                                        add_css_class: "center-canvas",

                                        // State A: Full-Canvas Literary Vault Hub (Welcome Screen)
                                        gtk::Box {
                                            #[watch]
                                            set_visible: model.center_state() == CenterState::Welcome,
                                            set_orientation: gtk::Orientation::Vertical,
                                            set_spacing: 22,
                                            set_vexpand: true,
                                            set_hexpand: true,
                                            set_valign: gtk::Align::Center,
                                            set_halign: gtk::Align::Center,
                                            set_margin_all: 32,

                                            // Hero Identity
                                            gtk::Box {
                                                set_orientation: gtk::Orientation::Vertical,
                                                set_spacing: 8,
                                                set_halign: gtk::Align::Center,

                                                gtk::Image {
                                                    set_icon_name: Some("accessories-text-editor-symbolic"),
                                                    set_pixel_size: 44,
                                                    set_opacity: 0.78,
                                                    set_margin_bottom: 4,
                                                },

                                                gtk::Label {
                                                    #[watch]
                                                    set_label: model.locale.tr("Loom Studio", "Loom Studio"),
                                                    add_css_class: "welcome-title",
                                                },

                                                gtk::Label {
                                                    #[watch]
                                                    set_label: model.locale.tr(
                                                        "Ruang tulis novel & worldbuilding berbasis berkas Markdown lokal",
                                                        "Local-first Markdown novel writing & worldbuilding studio",
                                                    ),
                                                    set_justify: gtk::Justification::Center,
                                                    add_css_class: "welcome-subtitle",
                                                },
                                            },

                                            // Tactile Vault Action Card Hub
                                            gtk::Box {
                                                set_orientation: gtk::Orientation::Vertical,
                                                set_spacing: 4,
                                                set_width_request: 430,
                                                add_css_class: "welcome-hub-card",

                                                // Action 1: Open Existing Vault
                                                gtk::Button {
                                                    add_css_class: "flat",
                                                    add_css_class: "welcome-action-row",
                                                    connect_clicked => AppMsg::RequestOpenVaultDialog,

                                                    #[wrap(Some)]
                                                    set_child = &gtk::Box {
                                                        set_orientation: gtk::Orientation::Horizontal,
                                                        set_spacing: 12,

                                                        gtk::Image {
                                                            set_icon_name: Some("folder-open-symbolic"),
                                                            set_pixel_size: 18,
                                                            set_opacity: 0.78,
                                                            set_valign: gtk::Align::Center,
                                                        },

                                                        gtk::Box {
                                                            set_orientation: gtk::Orientation::Vertical,
                                                            set_spacing: 2,
                                                            set_hexpand: true,

                                                            gtk::Label {
                                                                #[watch]
                                                                set_label: model.locale.tr("Buka Folder Vault…", "Open Vault Folder…"),
                                                                set_halign: gtk::Align::Start,
                                                                add_css_class: "studio-mode-title",
                                                            },
                                                            gtk::Label {
                                                                #[watch]
                                                                set_label: model.locale.tr(
                                                                    "Lanjutkan menulis dari direktori berkas .md lokal yang sudah ada",
                                                                    "Open an existing local Markdown (.md) project folder",
                                                                ),
                                                                set_halign: gtk::Align::Start,
                                                                add_css_class: "studio-mode-sub",
                                                            },
                                                        },

                                                        gtk::Label {
                                                            set_label: "Ctrl+O",
                                                            set_valign: gtk::Align::Center,
                                                            add_css_class: "kbd-pill",
                                                        },
                                                    },
                                                },

                                                gtk::Separator {
                                                    set_orientation: gtk::Orientation::Horizontal,
                                                    set_margin_start: 12,
                                                    set_margin_end: 12,
                                                },

                                                // Action 2: Create New Vault
                                                gtk::Button {
                                                    add_css_class: "flat",
                                                    add_css_class: "welcome-action-row",
                                                    connect_clicked => AppMsg::RequestInitVaultDialog,

                                                    #[wrap(Some)]
                                                    set_child = &gtk::Box {
                                                        set_orientation: gtk::Orientation::Horizontal,
                                                        set_spacing: 12,

                                                        gtk::Image {
                                                            set_icon_name: Some("folder-new-symbolic"),
                                                            set_pixel_size: 18,
                                                            set_opacity: 0.78,
                                                            set_valign: gtk::Align::Center,
                                                        },

                                                        gtk::Box {
                                                            set_orientation: gtk::Orientation::Vertical,
                                                            set_spacing: 2,
                                                            set_hexpand: true,

                                                            gtk::Label {
                                                                #[watch]
                                                                set_label: model.locale.tr("Buat Vault Proyek Baru…", "Create New Project Vault…"),
                                                                set_halign: gtk::Align::Start,
                                                                add_css_class: "studio-mode-title",
                                                            },
                                                            gtk::Label {
                                                                #[watch]
                                                                set_label: model.locale.tr(
                                                                    "Siapkan struktur folder Manuscript/ & Worldbuilding/ baru",
                                                                    "Initialize a fresh Manuscript/ & Worldbuilding/ directory",
                                                                ),
                                                                set_halign: gtk::Align::Start,
                                                                add_css_class: "studio-mode-sub",
                                                            },
                                                        },

                                                        gtk::Image {
                                                            set_icon_name: Some("go-next-symbolic"),
                                                            set_pixel_size: 14,
                                                            set_opacity: 0.45,
                                                            set_valign: gtk::Align::Center,
                                                        },
                                                    },
                                                },

                                                gtk::Separator {
                                                    #[watch]
                                                    set_visible: model.sample_vault_path.is_some(),
                                                    set_orientation: gtk::Orientation::Horizontal,
                                                    set_margin_start: 12,
                                                    set_margin_end: 12,
                                                },

                                                // Action 3: Explore Sample Novel
                                                gtk::Button {
                                                    #[watch]
                                                    set_visible: model.sample_vault_path.is_some(),
                                                    add_css_class: "flat",
                                                    add_css_class: "welcome-action-row",
                                                    connect_clicked => AppMsg::OpenSampleVault,

                                                    #[wrap(Some)]
                                                    set_child = &gtk::Box {
                                                        set_orientation: gtk::Orientation::Horizontal,
                                                        set_spacing: 12,

                                                        gtk::Image {
                                                            set_icon_name: Some("accessories-dictionary-symbolic"),
                                                            set_pixel_size: 18,
                                                            set_opacity: 0.78,
                                                            set_valign: gtk::Align::Center,
                                                        },

                                                        gtk::Box {
                                                            set_orientation: gtk::Orientation::Vertical,
                                                            set_spacing: 2,
                                                            set_hexpand: true,

                                                            gtk::Label {
                                                                #[watch]
                                                                set_label: model.locale.tr(
                                                                    "Jelajahi Contoh Novel (Lautan Kabut Utara)",
                                                                    "Explore Sample Novel (Lautan Kabut Utara)",
                                                                ),
                                                                set_halign: gtk::Align::Start,
                                                                add_css_class: "studio-mode-title",
                                                            },
                                                            gtk::Label {
                                                                #[watch]
                                                                set_label: model.locale.tr(
                                                                    "Contoh naskah siap pakai lengkap dengan bab, karakter & [[WikiLinks]]",
                                                                    "Ready-to-explore sample manuscript with chapters, lore & [[WikiLinks]]",
                                                                ),
                                                                set_halign: gtk::Align::Start,
                                                                add_css_class: "studio-mode-sub",
                                                            },
                                                        },

                                                        gtk::Image {
                                                            set_icon_name: Some("go-next-symbolic"),
                                                            set_pixel_size: 14,
                                                            set_opacity: 0.45,
                                                            set_valign: gtk::Align::Center,
                                                        },
                                                    },
                                                },
                                            },
                                        },

                                        // State B: Vault Open, No Document Selected Yet
                                        adw::StatusPage {
                                            #[watch]
                                            set_visible: model.center_state() == CenterState::EmptyVault,
                                            set_vexpand: true,
                                            set_icon_name: Some("document-edit-symbolic"),
                                            #[watch]
                                            set_title: model.locale.tr("Pilih Adegan atau Bab", "Select a Scene or Chapter"),
                                            #[watch]
                                            set_description: Some(model.locale.tr(
                                                "Pilih berkas di panel kiri untuk mulai menulis, atau klik nama bab untuk membuka mode Scrivenings.",
                                                "Choose a file from the left Binder to start writing, or click a chapter header for Scrivenings mode.",
                                            )),
                                        },

                                        // State C: Single-Scene / Lore Note Editor + Whisper-Quiet Properties Strip
                                        gtk::Box {
                                            #[watch]
                                            set_visible: model.center_state() == CenterState::Editor,
                                            set_orientation: gtk::Orientation::Vertical,
                                            set_hexpand: true,
                                            set_vexpand: true,

                                            adw::Clamp {
                                                #[watch]
                                                set_visible: !model.distraction_free,
                                                #[watch]
                                                set_maximum_size: model.appearance.max_line_width_px.clamp(400, 1200) as i32 + 80,
                                                set_tightening_threshold: 0,
                                                #[wrap(Some)]
                                                set_child = &gtk::Box {
                                                    #[local_ref]
                                                    frontmatter_props_widget -> gtk::Box {},
                                                },
                                            },

                                            gtk::ScrolledWindow {
                                                set_hexpand: true,
                                                set_vexpand: true,
                                                set_hscrollbar_policy: gtk::PolicyType::Automatic,
                                                #[wrap(Some)]
                                                set_child = &adw::Clamp {
                                                    #[watch]
                                                    set_maximum_size: model.appearance.max_line_width_px.clamp(400, 1200) as i32 + 80,
                                                    set_tightening_threshold: 0,
                                                    #[watch]
                                                    set_width_request: model.appearance.max_line_width_px.clamp(400, 1200) as i32 + 80,
                                                    set_child: Some(source_view),
                                                },
                                            },
                                        },

                                        // State D: Continuous Mode (Scrivenings)
                                        gtk::ScrolledWindow {
                                            #[watch]
                                            set_visible: model.center_state() == CenterState::Scrivenings,
                                            set_hexpand: true,
                                            set_vexpand: true,
                                            set_hscrollbar_policy: gtk::PolicyType::Automatic,
                                            #[wrap(Some)]
                                            set_child = &adw::Clamp {
                                                #[watch]
                                                set_maximum_size: model.appearance.max_line_width_px.clamp(400, 1200) as i32 + 80,
                                                set_tightening_threshold: 0,
                                                #[watch]
                                                set_width_request: model.appearance.max_line_width_px.clamp(400, 1200) as i32 + 80,
                                                set_child: Some(scrivenings_container),
                                            },
                                        },

                                        // State E: Tactile Corkboard
                                        #[local_ref]
                                        corkboard_container -> gtk::Box {
                                            #[watch]
                                            set_visible: model.center_state() == CenterState::Corkboard,
                                        },
                                    },

                                    // Split View Reference Sheet Pane
                                    #[wrap(Some)]
                                    set_end_child = &gtk::Box {
                                        #[watch]
                                        set_visible: model.show_split_view && !model.distraction_free,
                                        set_orientation: gtk::Orientation::Vertical,
                                        set_width_request: 310,
                                        set_hexpand: true,
                                        set_vexpand: true,
                                        add_css_class: "split-view-pane",

                                        gtk::Box {
                                            set_orientation: gtk::Orientation::Horizontal,
                                            set_spacing: 8,
                                            add_css_class: "split-view-header",

                                            gtk::Image {
                                                set_icon_name: Some("user-bookmarks-symbolic"),
                                                set_pixel_size: 13,
                                                set_opacity: 0.60,
                                            },

                                            gtk::Label {
                                                #[watch]
                                                set_label: if model.split_title.is_empty() {
                                                    model.locale.tr("Referensi", "Reference")
                                                } else {
                                                    model.split_title.as_str()
                                                },
                                                set_hexpand: true,
                                                set_halign: gtk::Align::Start,
                                                set_ellipsize: gtk::pango::EllipsizeMode::End,
                                                add_css_class: "binder-project-title",
                                            },

                                            gtk::MenuButton {
                                                #[watch]
                                                set_label: model.locale.tr("Ganti", "Switch"),
                                                add_css_class: "flat",
                                                set_popover: Some(&split_picker_pop),
                                            },

                                            gtk::Button {
                                                set_icon_name: "window-close-symbolic",
                                                add_css_class: "flat",
                                                add_css_class: "compact-icon-btn",
                                                set_tooltip_text: Some("Close Split View"),
                                                connect_clicked => AppMsg::CloseSplitView,
                                            },
                                        },

                                        gtk::ScrolledWindow {
                                            set_hexpand: true,
                                            set_vexpand: true,
                                            set_child: Some(split_source_view),
                                        },
                                    },
                                },

                                // COLUMN 3: Right Sidebar — Clean 3-Tab Inspector (`Catatan` | `Tautan` | `Target`)
                                #[wrap(Some)]
                                set_end_child = &gtk::Box {
                                    #[watch]
                                    set_visible: model.show_inspector && !model.distraction_free && model.vault.is_some(),
                                    set_orientation: gtk::Orientation::Vertical,
                                    set_width_request: 280,
                                    add_css_class: "inspector-sidebar",

                                    // Segmented 3-Tab Switcher
                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Horizontal,
                                        set_homogeneous: true,
                                        add_css_class: "linked",
                                        add_css_class: "inspector-header",

                                        gtk::Button {
                                            #[watch]
                                            set_label: model.locale.tr("Catatan", "Notes"),
                                            #[watch]
                                            set_class_active: ("studio-segment-active", model.inspector_tab == InspectorTab::Notes),
                                            connect_clicked => AppMsg::SetInspectorTab(InspectorTab::Notes),
                                        },

                                        gtk::Button {
                                            #[watch]
                                            set_label: &if model.backlink_count > 0 {
                                                format!("{} ({})", model.locale.tr("Tautan", "Links"), model.backlink_count)
                                            } else {
                                                model.locale.tr("Tautan", "Links").to_string()
                                            },
                                            #[watch]
                                            set_class_active: ("studio-segment-active", model.inspector_tab == InspectorTab::Links),
                                            connect_clicked => AppMsg::SetInspectorTab(InspectorTab::Links),
                                        },

                                        gtk::Button {
                                            #[watch]
                                            set_label: model.locale.tr("Target", "Goals"),
                                            #[watch]
                                            set_class_active: ("studio-segment-active", model.inspector_tab == InspectorTab::Goals),
                                            connect_clicked => AppMsg::SetInspectorTab(InspectorTab::Goals),
                                        },
                                    },

                                    gtk::ScrolledWindow {
                                        set_hscrollbar_policy: gtk::PolicyType::Never,
                                        set_vexpand: true,

                                        gtk::Box {
                                            set_orientation: gtk::Orientation::Vertical,
                                            set_spacing: 10,
                                            set_margin_top: 4,
                                            // Keep the last Inspector controls reachable above the floating bar.
                                            set_margin_bottom: 46,
                                            set_margin_start: 12,
                                            set_margin_end: 12,

                                            // === TAB 1: NOTES, METADATA & SYNOPSIS ===
                                            gtk::Box {
                                                #[watch]
                                                set_visible: model.inspector_tab == InspectorTab::Notes,
                                                set_orientation: gtk::Orientation::Vertical,
                                                set_spacing: 10,
                                                add_css_class: "inspector-section",

                                                gtk::Label {
                                                    #[watch]
                                                    set_visible: model.active_file.is_none(),
                                                    #[watch]
                                                    set_label: model.locale.tr(
                                                        "Pilih adegan atau catatan untuk melihat metadata.",
                                                        "Select a scene or note to view its metadata.",
                                                    ),
                                                    set_halign: gtk::Align::Start,
                                                    set_wrap: true,
                                                    add_css_class: "inspector-stat-label",
                                                },

                                                // Active Document Metadata Card
                                                gtk::Box {
                                                    #[watch]
                                                    set_visible: model.active_file.is_some(),
                                                    set_orientation: gtk::Orientation::Vertical,
                                                    set_spacing: 6,
                                                    add_css_class: "inspector-card",

                                                    gtk::Label {
                                                        #[watch]
                                                        set_label: &model.active_title,
                                                        set_halign: gtk::Align::Start,
                                                        set_wrap: true,
                                                        add_css_class: "binder-project-title",
                                                    },

                                                    gtk::Label {
                                                        #[watch]
                                                        set_visible: !model.active_group.is_empty(),
                                                        #[watch]
                                                        set_label: &model.chapter_display(&model.active_group),
                                                        #[watch]
                                                        set_tooltip_text: Some(&model.active_rel_path),
                                                        set_halign: gtk::Align::Start,
                                                        set_ellipsize: gtk::pango::EllipsizeMode::End,
                                                        add_css_class: "word-pill",
                                                    },

                                                    gtk::Label {
                                                        #[watch]
                                                        set_label: model.locale.tr("Status", "Status"),
                                                        set_halign: gtk::Align::Start,
                                                        set_margin_top: 4,
                                                        add_css_class: "inspector-stat-label",
                                                    },

                                                    #[local_ref]
                                                    status_dropdown -> gtk::DropDown {},

                                                    gtk::Label {
                                                        #[watch]
                                                        set_label: model.locale.tr("Sudut Pandang (POV)", "Point of View (POV)"),
                                                        set_halign: gtk::Align::Start,
                                                        set_margin_top: 4,
                                                        add_css_class: "inspector-stat-label",
                                                    },

                                                    #[local_ref]
                                                    pov_entry -> gtk::Entry {},
                                                },

                                                // Synopsis Card
                                                gtk::Box {
                                                    #[watch]
                                                    set_visible: model.active_file.is_some(),
                                                    set_orientation: gtk::Orientation::Vertical,
                                                    set_spacing: 6,
                                                    add_css_class: "inspector-card",

                                                    gtk::Label {
                                                        #[watch]
                                                        set_label: model.locale.tr("SINOPSIS", "SYNOPSIS"),
                                                        set_halign: gtk::Align::Start,
                                                        add_css_class: "section-heading",
                                                    },

                                                    #[local_ref]
                                                    synopsis_view -> gtk::TextView {},
                                                },

                                                // Author Notes Card
                                                gtk::Box {
                                                    #[watch]
                                                    set_visible: model.active_file.is_some(),
                                                    set_orientation: gtk::Orientation::Vertical,
                                                    set_spacing: 6,
                                                    add_css_class: "inspector-card",

                                                    gtk::Label {
                                                        #[watch]
                                                        set_label: model.locale.tr("CATATAN PENULIS", "AUTHOR NOTES"),
                                                        set_halign: gtk::Align::Start,
                                                        add_css_class: "section-heading",
                                                    },

                                                    #[local_ref]
                                                    notes_view -> gtk::TextView {},
                                                },

                                                // Subtle 1-Line Document Stats + Quiet Move-to-Trash Action
                                                gtk::Box {
                                                    #[watch]
                                                    set_visible: model.active_file.is_some(),
                                                    set_orientation: gtk::Orientation::Vertical,
                                                    set_spacing: 6,
                                                    set_margin_top: 2,

                                                    gtk::Label {
                                                        #[watch]
                                                        set_label: &format!(
                                                            "{} {}  ·  {} {}  ·  ~{} {}",
                                                            format_count(model.active_stats.words, model.locale),
                                                            model.locale.tr("words", "words"),
                                                            model.active_stats.paragraphs,
                                                            model.locale.tr("paragraf", "paragraphs"),
                                                            model.active_stats.reading_minutes,
                                                            model.locale.tr("mnt baca", "min read"),
                                                        ),
                                                        set_halign: gtk::Align::Start,
                                                        add_css_class: "inspector-stat-inline",
                                                    },

                                                    gtk::Button {
                                                        add_css_class: "flat",
                                                        add_css_class: "subtle-trash-btn",
                                                        set_halign: gtk::Align::Start,
                                                        connect_clicked => AppMsg::MoveActiveToTrash,

                                                        #[wrap(Some)]
                                                        set_child = &gtk::Box {
                                                            set_orientation: gtk::Orientation::Horizontal,
                                                            set_spacing: 6,
                                                            gtk::Image {
                                                                set_icon_name: Some("user-trash-symbolic"),
                                                                set_pixel_size: 13,
                                                            },
                                                            gtk::Label {
                                                                #[watch]
                                                                set_label: model.locale.tr("Move to Trash", "Move to Trash"),
                                                            },
                                                        },
                                                    },
                                                },
                                            },

                                            // === TAB 2: BACKLINKS & TAGS ===
                                            gtk::Box {
                                                #[watch]
                                                set_visible: model.inspector_tab == InspectorTab::Links,
                                                set_orientation: gtk::Orientation::Vertical,
                                                set_spacing: 10,
                                                add_css_class: "inspector-section",

                                                gtk::Box {
                                                    #[watch]
                                                    set_visible: !model.active_tags_line.is_empty(),
                                                    set_orientation: gtk::Orientation::Vertical,
                                                    set_spacing: 6,
                                                    add_css_class: "inspector-card",

                                                    gtk::Label {
                                                        #[watch]
                                                        set_label: model.locale.tr("TAG DOKUMEN", "DOCUMENT TAGS"),
                                                        set_halign: gtk::Align::Start,
                                                        add_css_class: "section-heading",
                                                    },

                                                    gtk::Label {
                                                        #[watch]
                                                        set_label: &model.active_tags_line,
                                                        set_halign: gtk::Align::Start,
                                                        set_wrap: true,
                                                        add_css_class: "tag-chip",
                                                    },
                                                },

                                                gtk::Box {
                                                    set_orientation: gtk::Orientation::Vertical,
                                                    set_spacing: 6,
                                                    add_css_class: "inspector-card",

                                                    gtk::Label {
                                                        #[watch]
                                                        set_label: &format!(
                                                            "{} ({})",
                                                            model.locale.tr("TAUTAN BALIK", "BACKLINKS"),
                                                            model.backlink_count
                                                        ),
                                                        set_halign: gtk::Align::Start,
                                                        add_css_class: "section-heading",
                                                    },

                                                    gtk::Label {
                                                        #[watch]
                                                        set_visible: model.backlink_count == 0,
                                                        #[watch]
                                                        set_label: model.locale.tr(
                                                            "Belum ada [[WikiLink]] dari berkas lain yang merujuk ke catatan ini.",
                                                            "No incoming [[WikiLinks]] reference this document yet.",
                                                        ),
                                                        set_halign: gtk::Align::Start,
                                                        set_wrap: true,
                                                        add_css_class: "inspector-stat-label",
                                                    },

                                                    #[local_ref]
                                                    backlinks_box -> gtk::Box {
                                                        set_orientation: gtk::Orientation::Vertical,
                                                        set_spacing: 4,
                                                    },
                                                },
                                            },

                                            // === TAB 3: WRITING GOALS & VERSION SNAPSHOTS ===
                                            gtk::Box {
                                                #[watch]
                                                set_visible: model.inspector_tab == InspectorTab::Goals,
                                                set_orientation: gtk::Orientation::Vertical,
                                                set_spacing: 10,
                                                add_css_class: "inspector-section",

                                                // Writing Targets Card
                                                gtk::Box {
                                                    #[watch]
                                                    set_visible: model.vault.is_some(),
                                                    set_orientation: gtk::Orientation::Vertical,
                                                    set_spacing: 8,
                                                    add_css_class: "inspector-card",

                                                    gtk::Box {
                                                        set_orientation: gtk::Orientation::Horizontal,
                                                        gtk::Label {
                                                            #[watch]
                                                            set_label: model.locale.tr("TARGET MENULIS", "WRITING GOALS"),
                                                            set_hexpand: true,
                                                            set_halign: gtk::Align::Start,
                                                            add_css_class: "section-heading",
                                                        },
                                                        gtk::MenuButton {
                                                            set_icon_name: "emblem-system-symbolic",
                                                            add_css_class: "flat",
                                                            add_css_class: "compact-icon-btn",
                                                            set_tooltip_text: Some("Set daily and manuscript word targets"),
                                                            set_popover: Some(&targets_popover),
                                                        },
                                                    },

                                                    gtk::Box {
                                                        set_orientation: gtk::Orientation::Horizontal,
                                                        gtk::Label {
                                                            #[watch]
                                                            set_label: model.locale.tr("Penambahan teramati hari ini", "Observed additions today"),
                                                            set_tooltip_text: Some("Observed increases in manuscript word count, not an exact count of all words typed."),
                                                            set_hexpand: true,
                                                            set_halign: gtk::Align::Start,
                                                            add_css_class: "inspector-stat-label",
                                                        },
                                                        gtk::Label {
                                                            #[watch]
                                                            set_label: &format!(
                                                                "{} / {}",
                                                                format_count(model.daily_progress().words_today, model.locale),
                                                                format_count(model.daily_progress().daily_goal, model.locale)
                                                            ),
                                                            add_css_class: "inspector-stat-inline",
                                                        },
                                                    },

                                                    gtk::ProgressBar {
                                                        #[watch]
                                                        set_fraction: model.daily_progress().fraction,
                                                    },

                                                    gtk::Box {
                                                        set_orientation: gtk::Orientation::Horizontal,
                                                        set_margin_top: 4,
                                                        gtk::Label {
                                                            #[watch]
                                                            set_label: model.locale.tr("Total Naskah", "Manuscript"),
                                                            set_hexpand: true,
                                                            set_halign: gtk::Align::Start,
                                                            add_css_class: "inspector-stat-label",
                                                        },
                                                        gtk::Label {
                                                            #[watch]
                                                            set_label: &format!(
                                                                "{} / {}",
                                                                format_count(model.manuscript_total_words(), model.locale),
                                                                format_count(model.manuscript_goal_words(), model.locale)
                                                            ),
                                                            add_css_class: "inspector-stat-inline",
                                                        },
                                                    },

                                                    gtk::ProgressBar {
                                                        #[watch]
                                                        set_fraction: model.manuscript_goal_fraction(),
                                                    },
                                                },

                                                // Version Snapshots Card
                                                gtk::Box {
                                                    #[watch]
                                                    set_visible: model.active_file.is_some(),
                                                    set_orientation: gtk::Orientation::Vertical,
                                                    set_spacing: 8,
                                                    add_css_class: "inspector-card",

                                                    gtk::Box {
                                                        set_orientation: gtk::Orientation::Horizontal,
                                                        set_spacing: 4,

                                                        gtk::Label {
                                                            #[watch]
                                                            set_label: model.locale.tr("SNAPSHOT VERSI", "SNAPSHOTS"),
                                                            set_hexpand: true,
                                                            set_halign: gtk::Align::Start,
                                                            add_css_class: "section-heading",
                                                        },

                                                        gtk::MenuButton {
                                                            #[watch]
                                                            set_label: model.locale.tr("+ Save", "+ Save"),
                                                            add_css_class: "flat",
                                                            set_tooltip_text: Some("Save a scene snapshot (Ctrl+Shift+S)"),
                                                            set_popover: Some(&snapshot_popover),
                                                        },
                                                    },

                                                    gtk::Label {
                                                        #[watch]
                                                        set_visible: model.snapshot_count == 0,
                                                        #[watch]
                                                        set_label: model.locale.tr(
                                                            "Belum ada snapshot tersimpan untuk adegan ini.",
                                                            "No saved snapshots for this scene yet.",
                                                        ),
                                                        set_halign: gtk::Align::Start,
                                                        set_wrap: true,
                                                        add_css_class: "inspector-stat-label",
                                                    },

                                                    #[local_ref]
                                                    snapshots_box -> gtk::Box {
                                                        set_orientation: gtk::Orientation::Vertical,
                                                        set_spacing: 4,
                                                    },
                                                },
                                            },
                                        },
                                    },
                                },
                            },
                        },

                        },
                    },
                },
            },
        }
    }

    fn init(
        initial_vault: Self::Init,
        root: Self::Root,
        sender: ComponentSender<Self>,
    ) -> ComponentParts<Self> {
        sourceview5::init();
        relm4::set_global_css(include_str!("style.css"));

        let toast_overlay = adw::ToastOverlay::new();

        let editor = {
            let tx_edit = sender.input_sender().clone();
            let tx_nav = sender.input_sender().clone();
            MarkdownEditor::new(
                move |text| {
                    let _ = tx_edit.send(AppMsg::BufferEdited(text));
                },
                move |nav| match nav {
                    WikiLinkNavAction::OpenPrimary(target) => {
                        let _ = tx_nav.send(AppMsg::OpenDocument(target));
                    }
                    WikiLinkNavAction::OpenInSplitView(target) => {
                        let _ = tx_nav.send(AppMsg::OpenInSplitView(target));
                    }
                    WikiLinkNavAction::CreateAndOpen {
                        target,
                        open_in_split,
                    } => {
                        let _ = tx_nav.send(AppMsg::FollowOrCreateWikiLink {
                            target,
                            open_in_split,
                        });
                    }
                },
            )
        };

        let split_editor = {
            let tx_edit = sender.input_sender().clone();
            let tx_nav = sender.input_sender().clone();
            MarkdownEditor::new(
                move |text| {
                    let _ = tx_edit.send(AppMsg::SplitBufferEdited(text));
                },
                move |nav| match nav {
                    WikiLinkNavAction::OpenPrimary(target) => {
                        let _ = tx_nav.send(AppMsg::OpenDocument(target));
                    }
                    WikiLinkNavAction::OpenInSplitView(target) => {
                        let _ = tx_nav.send(AppMsg::OpenInSplitView(target));
                    }
                    WikiLinkNavAction::CreateAndOpen {
                        target,
                        open_in_split,
                    } => {
                        let _ = tx_nav.send(AppMsg::FollowOrCreateWikiLink {
                            target,
                            open_in_split,
                        });
                    }
                },
            )
        };

        let frontmatter_bar = FrontmatterPropertiesBar::new(&sender);
        let scrivenings = ScriveningsChapterView::new();
        let corkboard = CorkboardView::new(&sender);
        let typography_css = gtk::CssProvider::new();
        if let Some(display) = gdk::Display::default() {
            gtk::style_context_add_provider_for_display(
                &display,
                &typography_css,
                gtk::STYLE_PROVIDER_PRIORITY_USER,
            );
        }
        let inspector_controls = InspectorControls::new(&sender);
        let quick_switcher = QuickSwitcherWidgets::new(&sender);

        let split_picker_pop = gtk::Popover::new();
        let split_picker_box = gtk::Box::new(gtk::Orientation::Vertical, 2);
        split_picker_box.set_margin_top(8);
        split_picker_box.set_margin_bottom(8);
        split_picker_box.set_margin_start(8);
        split_picker_box.set_margin_end(8);
        {
            let scroller = gtk::ScrolledWindow::new();
            scroller.set_hscrollbar_policy(gtk::PolicyType::Never);
            scroller.set_min_content_width(250);
            scroller.set_min_content_height(200);
            scroller.set_child(Some(&split_picker_box));
            split_picker_pop.set_child(Some(&scroller));
        }

        {
            let tx_scheme = sender.input_sender().clone();
            adw::StyleManager::default().connect_dark_notify(move |_| {
                let _ = tx_scheme.send(AppMsg::SyncEditorColorScheme);
            });
        }

        {
            let tx_close = sender.input_sender().clone();
            root.connect_close_request(move |_| {
                let _ = tx_close.send(AppMsg::RequestQuit);
                glib::Propagation::Stop
            });
        }

        install_window_shortcuts(&root, &sender);

        let manuscript_items = FactoryVecDeque::builder()
            .launch_default()
            .forward(sender.input_sender(), |output| match output {
                BinderOutput::OpenEntry(path) => AppMsg::OpenDocument(path),
                BinderOutput::OpenChapterScrivenings(group) => {
                    AppMsg::OpenChapterScrivenings(group)
                }
                BinderOutput::OpenChapterCorkboard(group) => AppMsg::OpenChapterCorkboard(group),
                BinderOutput::RenameChapter(group) => AppMsg::RequestRenameChapterFor(group),
                BinderOutput::AddScene(group) => AppMsg::RequestSceneInChapter(group),
                BinderOutput::DeleteScene(path) => AppMsg::ConfirmTrashEntry(path),
                BinderOutput::DeleteChapter(group) => AppMsg::ConfirmTrashChapter(group),
                BinderOutput::ReorderEntry { dragged, target } => {
                    AppMsg::ReorderManuscript { dragged, target }
                }
                BinderOutput::MoveByOffset { path, offset } => {
                    AppMsg::MoveManuscriptOffset { path, offset }
                }
            });

        let worldbuilding_items = FactoryVecDeque::builder()
            .launch_default()
            .forward(sender.input_sender(), |output| match output {
                BinderOutput::OpenEntry(path) => AppMsg::OpenDocument(path),
                BinderOutput::OpenChapterScrivenings(group) => {
                    AppMsg::OpenChapterScrivenings(group)
                }
                BinderOutput::OpenChapterCorkboard(group) => AppMsg::OpenChapterCorkboard(group),
                BinderOutput::RenameChapter(group) => AppMsg::RequestRenameChapterFor(group),
                BinderOutput::AddScene(group) => AppMsg::RequestSceneInChapter(group),
                BinderOutput::DeleteScene(path) => AppMsg::ConfirmTrashEntry(path),
                BinderOutput::DeleteChapter(group) => AppMsg::ConfirmTrashChapter(group),
                BinderOutput::ReorderEntry { dragged, target } => {
                    AppMsg::ReorderManuscript { dragged, target }
                }
                BinderOutput::MoveByOffset { path, offset } => {
                    AppMsg::MoveManuscriptOffset { path, offset }
                }
            });

        let backlinks_items = FactoryVecDeque::builder()
            .launch_default()
            .forward(sender.input_sender(), |output| match output {
                BacklinkRowOutput::OpenSource(path) => AppMsg::OpenDocument(path),
                BacklinkRowOutput::OpenSourceInSplit(path) => AppMsg::OpenInSplitView(path),
            });

        let snapshots_items = FactoryVecDeque::builder()
            .launch_default()
            .forward(sender.input_sender(), |output| match output {
                SnapshotRowOutput::RestoreSnapshot(id) => AppMsg::RestoreSnapshot(id),
            });

        let trash_items = FactoryVecDeque::builder()
            .launch_default()
            .forward(sender.input_sender(), |output| match output {
                TrashRowOutput::RestoreFromTrash(id) => AppMsg::RestoreFromTrash(id),
                TrashRowOutput::DeleteFromTrash(id) => AppMsg::ConfirmPermanentDelete(id),
            });

        let new_chapter_popover = {
            let tx = sender.input_sender().clone();
            let pop = gtk::Popover::new();
            let content = gtk::Box::new(gtk::Orientation::Vertical, 8);
            content.set_margin_top(12);
            content.set_margin_bottom(12);
            content.set_margin_start(12);
            content.set_margin_end(12);
            content.set_width_request(264);
            let label = gtk::Label::new(Some("New Chapter Title"));
            label.set_halign(gtk::Align::Start);
            let entry = gtk::Entry::new();
            entry.set_placeholder_text(Some("e.g. Journey North"));
            let button = gtk::Button::with_label("Create Chapter");
            button.add_css_class("suggested-action");
            let entry_clone = entry.clone();
            let pop_weak = pop.downgrade();
            button.connect_clicked(move |_| {
                let title = entry_clone.text().to_string();
                if !title.trim().is_empty() {
                    let _ = tx.send(AppMsg::CreateChapter(title));
                    entry_clone.set_text("");
                    if let Some(pop) = pop_weak.upgrade() { pop.popdown(); }
                }
            });
            let button_clone = button.clone();
            entry.connect_activate(move |_| button_clone.emit_clicked());
            content.append(&label);
            content.append(&entry);
            content.append(&button);
            pop.set_child(Some(&content));
            pop
        };

        let new_lore_popover = {
            let tx = sender.input_sender().clone();
            build_lore_popover(move |category, title| {
                let _ = tx.send(AppMsg::CreateLoreNote { category, title });
            })
        };

        let snapshot_popover = build_snapshot_popover(&sender);
        let targets_popover = build_targets_popover(&sender);

        let trash_popover = {
            let pop = gtk::Popover::new();
            let scroller = gtk::ScrolledWindow::new();
            scroller.set_hscrollbar_policy(gtk::PolicyType::Never);
            scroller.set_min_content_width(260);
            scroller.set_min_content_height(180);
            let trash_widget: &gtk::Box = trash_items.widget();
            trash_widget.set_orientation(gtk::Orientation::Vertical);
            trash_widget.set_margin_top(8);
            trash_widget.set_margin_bottom(8);
            trash_widget.set_margin_start(8);
            trash_widget.set_margin_end(8);
            trash_widget.set_spacing(4);
            scroller.set_child(Some(trash_widget));
            pop.set_child(Some(&scroller));
            pop
        };

        let sample_vault_path = {
            let candidate = PathBuf::from("examples/sample-vault");
            if candidate.is_dir() {
                Some(candidate)
            } else {
                None
            }
        };

        let split_picker_pop_local = split_picker_pop.clone();

        let model = App {
            main_window: root.clone(),
            toast_overlay,
            editor,
            split_editor,
            frontmatter_bar,
            scrivenings,
            corkboard,
            typography_css,
            inspector_controls,
            quick_switcher,
            split_picker_box,
            split_picker_pop,
            vault: None,
            watcher: None,
            disk_baselines: HashMap::new(),
            conflict_window: None,
            conflict_sender: sender.input_sender().clone(),
            manuscript_items,
            worldbuilding_items,
            backlinks_items,
            snapshots_items,
            trash_items,
            scrivenings_chapter: None,
            scrivenings_dirty: HashMap::new(),
            show_corkboard: false,
            corkboard_filter: None,
            show_split_view: false,
            split_file: None,
            split_title: String::new(),
            split_dirty: false,
            split_revision: 0,
            active_file: None,
            active_title: String::new(),
            active_group: String::new(),
            active_rel_path: String::new(),
            active_section: None,
            active_status: None,
            active_pov: None,
            active_synopsis: None,
            active_notes: None,
            active_tags_line: String::new(),
            active_stats: TextStats::default(),
            backlink_count: 0,
            snapshot_count: 0,
            trash_count: 0,
            inspector_tab: InspectorTab::Notes,
            is_dirty: false,
            edit_revision: 0,
            show_binder: false,
            show_inspector: false,
            distraction_free: false,
            prev_sidebars: (false, false),
            live_preview: true,
            reader_mode: false,
            focus_mode: false,
            typewriter_mode: false,
            smart_typography: true,
            appearance: EditorAppearance::default(),
            locale: UiLocale::En,
            theme: AppTheme::System,
            sample_vault_path,
        };

        model.apply_all_editor_prefs();

        let split_picker_pop = split_picker_pop_local;
        let quick_switcher_pop = model.quick_switcher.popover.clone();
        let toast_overlay = &model.toast_overlay;
        let manuscript_box = model.manuscript_items.widget();
        let worldbuilding_box = model.worldbuilding_items.widget();
        let backlinks_box = model.backlinks_items.widget();
        let snapshots_box = model.snapshots_items.widget();
        let source_view = &model.editor.view;
        let split_source_view = &model.split_editor.view;
        let frontmatter_props_widget = &model.frontmatter_bar.container;
        let scrivenings_container = &model.scrivenings.container;
        let corkboard_container = &model.corkboard.container;
        let status_dropdown = &model.inspector_controls.status_dropdown;
        let pov_entry = &model.inspector_controls.pov_entry;
        let synopsis_view = &model.inspector_controls.synopsis_view;
        let notes_view = &model.inspector_controls.notes_view;

        let widgets = view_output!();

        if let Some(vault_path) = initial_vault {
            sender.input(AppMsg::LoadVault(vault_path));
        }

        ComponentParts { model, widgets }
    }

    fn update(&mut self, msg: Self::Input, sender: ComponentSender<Self>) {
        match msg {
            AppMsg::RequestOpenVaultDialog => {
                let dialog = gtk::FileDialog::builder()
                    .title("Open Loom Vault Folder")
                    .modal(true)
                    .build();
                let tx = sender.input_sender().clone();
                dialog.select_folder(
                    Some(&self.main_window),
                    gtk::gio::Cancellable::NONE,
                    move |result| {
                        if let Ok(file) = result {
                            if let Some(path) = file.path() {
                                let _ = tx.send(AppMsg::LoadVault(path));
                            }
                        }
                    },
                );
            }

            AppMsg::RequestInitVaultDialog => {
                let dialog = gtk::FileDialog::builder()
                    .title("Choose a Folder for the New Vault")
                    .modal(true)
                    .build();
                let tx = sender.input_sender().clone();
                dialog.select_folder(
                    Some(&self.main_window),
                    gtk::gio::Cancellable::NONE,
                    move |result| {
                        if let Ok(file) = result {
                            if let Some(path) = file.path() {
                                let _ = tx.send(AppMsg::InitVaultAt(path));
                            }
                        }
                    },
                );
            }

            AppMsg::OpenSampleVault => {
                if let Some(sample) = self.sample_vault_path.clone() {
                    sender.input(AppMsg::LoadVault(sample));
                }
            }

            AppMsg::InitVaultAt(path) => {
                if !self.flush_all_pending_saves(&sender) { return; }
                self.scrivenings.clear();
                self.scrivenings_chapter = None;
                self.show_split_view = false;
                self.split_file = None;

                let book_title = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("New Novel")
                    .to_string();

                match Vault::init_new(&path, &book_title) {
                    Ok(vault) => {
                        let first_doc = vault.entries.first().map(|e| e.path.clone());
                        self.vault = Some(vault);
                        self.disk_baselines.clear();
                        self.attach_vault_index_to_editors();
                        self.start_vault_watcher(&sender);
                        self.active_file = None;
                        self.is_dirty = false;
                        self.rebuild_binder_lists(&sender);
                        self.quick_switcher
                            .populate_results(self.vault.as_ref(), "", &sender);
                        self.notify_toast("New vault created");
                        if let Some(doc) = first_doc {
                            sender.input(AppMsg::OpenDocument(doc));
                        }
                    }
                    Err(err) => {
                        self.notify_toast(&format!("Could not create vault: {err}"));
                    }
                }
            }

            AppMsg::LoadVault(path) => {
                if !self.flush_all_pending_saves(&sender) { return; }
                self.scrivenings.clear();
                self.scrivenings_chapter = None;
                self.show_corkboard = false;
                self.corkboard_filter = None;
                self.show_split_view = false;
                self.split_file = None;

                match Vault::open(&path) {
                    Ok(vault) => {
                        let title = vault.config.book.title.clone();
                        let loaded_appearance = vault.config.appearance.clone();
                        let first_doc = vault.entries.first().map(|e| e.path.clone());
                        self.vault = Some(vault);
                        self.disk_baselines.clear();
                        self.appearance = loaded_appearance;
                        self.locale = UiLocale::from_code("en");
                        self.apply_all_editor_prefs();
                        self.attach_vault_index_to_editors();
                        self.start_vault_watcher(&sender);
                        self.active_file = None;
                        self.active_title.clear();
                        self.active_group.clear();
                        self.active_rel_path.clear();
                        self.active_section = None;
                        self.active_status = None;
                        self.active_pov = None;
                        self.active_synopsis = None;
                        self.active_notes = None;
                        self.active_tags_line.clear();
                        self.active_stats = TextStats::default();
                        self.backlink_count = 0;
                        self.snapshot_count = 0;
                        self.is_dirty = false;

                        self.rebuild_binder_lists(&sender);
                        self.quick_switcher
                            .populate_results(self.vault.as_ref(), "", &sender);
                        self.notify_toast(&format!("Vault opened: {title}"));

                        if let Some(doc) = first_doc {
                            sender.input(AppMsg::OpenDocument(doc));
                        }
                    }
                    Err(err) => {
                        self.notify_toast(&format!("Could not open vault: {err}"));
                    }
                }
            }

            AppMsg::ReloadVault => {
                if !self.flush_all_pending_saves(&sender) { return; }
                if let Some(vault) = &mut self.vault {
                    match vault.reload() {
                        Ok(()) => {
                            self.attach_vault_index_to_editors();
                            self.rebuild_binder_lists(&sender);
                            if let Some(active) = self.active_file.clone() {
                                if vault_contains(self.vault.as_ref(), &active) {
                                    self.apply_active_metadata_from_vault(&active, &sender);
                                } else {
                                    self.active_file = None;
                                }
                            }
                            self.notify_toast("Vault files and SQLite index reloaded");
                        }
                        Err(err) => {
                            self.notify_toast(&format!("Could not reload: {err}"));
                        }
                    }
                }
            }

            AppMsg::ExternalFilesChanged(changed_paths) => {
                if !changed_paths.is_empty() && changed_paths.iter().all(|path| {
                    self.disk_baselines.get(path).is_some_and(|baseline| {
                        read_text_file(path).is_ok_and(|text| text == *baseline)
                    })
                }) { return; }
                let Some(vault) = &mut self.vault else {
                    return;
                };
                if vault.reload().is_ok() {
                    self.attach_vault_index_to_editors();
                    self.rebuild_binder_lists(&sender);

                    for path in &changed_paths {
                        if self.split_file.as_ref() == Some(path) && !self.split_dirty {
                            if let Ok(raw) = read_text_file(path) {
                                self.split_editor.sync_text_preserving_cursor(&raw);
                                self.disk_baselines.insert(path.clone(), raw);
                            }
                        }
                        if !self.scrivenings_dirty.contains_key(path) {
                            if let Some(slot) = self.scrivenings.slot_by_path(path) {
                                if let Ok(raw) = read_text_file(path) {
                                    slot.editor.sync_text_preserving_cursor(&raw);
                                    self.disk_baselines.insert(path.clone(), raw);
                                }
                            }
                        }
                    }

                    // Reload active file cleanly if it was modified externally and has no unsaved local edits
                    if let Some(active) = self.active_file.clone() {
                        let affected = changed_paths.iter().any(|p| p == &active);
                        if affected {
                            if !self.is_dirty && self.scrivenings_chapter.is_none() {
                                if let Ok(disk_raw) = read_text_file(&active) {
                                    self.editor.sync_text_preserving_cursor(&disk_raw);
                                    self.disk_baselines.insert(active.clone(), disk_raw);
                                }
                            } else {
                                self.notify_toast(
                                    "The active file changed outside Loom (local changes were preserved).",
                                );
                            }
                        }
                        if vault_contains(self.vault.as_ref(), &active) {
                            self.apply_active_metadata_from_vault(&active, &sender);
                        }
                    }
                }
            }

            AppMsg::OpenDocument(path) => {
                if !self.show_corkboard
                    && self.scrivenings_chapter.is_none()
                    && self.active_file.as_deref() == Some(path.as_path())
                {
                    self.editor.grab_editor_focus();
                    return;
                }

                if !self.flush_all_pending_saves(&sender) { return; }
                if self.split_file.as_deref() == Some(path.as_path()) {
                    self.split_file = None;
                    self.show_split_view = false;
                }
                self.show_corkboard = false;
                self.scrivenings.clear();
                self.scrivenings_chapter = None;

                match read_text_file(&path) {
                    Ok(content) => {
                        self.editor.load_text(&content);
                        self.disk_baselines.insert(path.clone(), content.clone());
                        if let Some(vault) = &mut self.vault {
                            vault.update_entry_from_content(&path, &content);
                        }
                        self.active_file = Some(path.clone());
                        self.is_dirty = false;
                        self.apply_active_metadata_from_vault(&path, &sender);
                        self.sync_binder_selection();
                        self.editor.grab_editor_focus();
                    }
                    Err(err) => {
                        self.notify_toast(&format!("Could not read file: {err}"));
                    }
                }
            }

            AppMsg::OpenInSplitView(path) => {
                if self.active_file.as_deref() == Some(path.as_path())
                    || self.scrivenings.slot_by_path(&path).is_some() {
                    self.notify_toast("File is already open in the main editor; choose another reference.");
                    return;
                }
                if !self.flush_split_document() { return; }
                match read_text_file(&path) {
                    Ok(content) => {
                        self.split_editor.load_text(&content);
                        self.disk_baselines.insert(path.clone(), content.clone());
                        self.split_title = self
                            .vault
                            .as_ref()
                            .and_then(|v| v.entry_by_path(&path))
                            .map(|e| e.display_title.clone())
                            .unwrap_or_else(|| {
                                path.file_stem()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("Referensi")
                                    .to_string()
                            });
                        self.split_file = Some(path);
                        self.split_dirty = false;
                        self.show_split_view = true;
                    }
                    Err(err) => {
                        self.notify_toast(&format!("Could not open in Split View: {err}"));
                    }
                }
            }

            AppMsg::ToggleSplitView => {
                if self.show_split_view {
                    if !self.flush_split_document() { return; }
                    self.show_split_view = false;
                } else {
                    self.show_split_view = true;
                    if self.split_file.is_none() {
                        // Automatically open the first Worldbuilding note (or fallback entry) as initial reference!
                        let default_ref = self.vault.as_ref().and_then(|v| {
                            v.entries
                                .iter()
                                .find(|e| e.section == VaultSection::Worldbuilding)
                                .or_else(|| v.entries.first())
                                .map(|e| e.path.clone())
                        });
                        if let Some(ref_path) = default_ref {
                            sender.input(AppMsg::OpenInSplitView(ref_path));
                        }
                    }
                }
            }

            AppMsg::CloseSplitView => {
                if !self.flush_split_document() { return; }
                self.show_split_view = false;
            }

            AppMsg::SplitBufferEdited(new_text) => {
                let Some(split_path) = self.split_file.clone() else {
                    return;
                };
                if let Some(vault) = &mut self.vault {
                    vault.update_entry_from_content(&split_path, &new_text);
                }
                self.sync_binder_item_meta_for(&split_path);
                self.rebuild_backlinks_and_tags();

                self.split_dirty = true;
                self.split_revision = self.split_revision.wrapping_add(1);
                let rev = self.split_revision;
                let tx = sender.input_sender().clone();
                glib::timeout_add_local_once(Duration::from_secs(2), move || {
                    let _ = tx.send(AppMsg::SplitAutoSaveTick(rev));
                });
            }

            AppMsg::SplitAutoSaveTick(rev) => {
                if self.split_dirty && self.split_revision == rev {
                    self.flush_split_document();
                }
            }

            AppMsg::OpenChapterScrivenings(chapter_group) => {
                if !self.flush_all_pending_saves(&sender) { return; }
                self.show_corkboard = false;
                let prefs = self.current_editor_prefs();

                let first_scene_path = {
                    let Some(vault) = &self.vault else {
                        return;
                    };
                    let scenes = vault.scenes_in_chapter(&chapter_group);
                    if scenes.is_empty() {
                        sender.input(AppMsg::RequestSceneInChapter(chapter_group.clone()));
                        return;
                    }
                    let first = scenes[0].path.clone();
                    if self.split_file.as_ref().is_some_and(|p| scenes.iter().any(|scene| &scene.path == p)) {
                        self.split_file = None;
                        self.show_split_view = false;
                    }
                    let mut contents = Vec::new();
                    for scene in &scenes {
                        match read_text_file(&scene.path) {
                            Ok(raw) => contents.push(raw),
                            Err(err) => {
                                self.notify_toast(&format!("Could not read scene; chapter was not opened: {err}"));
                                return;
                            }
                        }
                    }
                    for (scene, raw) in scenes.iter().zip(&contents) {
                        self.disk_baselines.insert(scene.path.clone(), raw.clone());
                    }
                    let chapter_display = self.chapter_display(&chapter_group);
                    self.scrivenings.load_chapter(
                        (&chapter_group, &chapter_display),
                        &scenes,
                        &contents,
                        prefs,
                        Some(vault.index.clone()),
                        &sender,
                    );
                    first
                };

                self.scrivenings_chapter = Some(chapter_group);
                self.is_dirty = false;
                self.active_file = Some(first_scene_path.clone());
                self.apply_active_metadata_from_vault(&first_scene_path, &sender);
                self.sync_binder_selection();
            }

            AppMsg::ScriveningsFocusScene(path) => {
                if self.active_file.as_deref() != Some(path.as_path()) {
                    self.active_file = Some(path.clone());
                    self.apply_active_metadata_from_vault(&path, &sender);
                    self.sync_binder_selection();
                }
            }

            AppMsg::ScriveningsSceneEdited { path, content } => {
                let stats = TextStats::compute(&content);
                if let Some(vault) = &mut self.vault {
                    vault.update_entry_from_content(&path, &content);
                }
                self.scrivenings.update_slot_badge(&path, None, stats.words);
                self.sync_binder_item_meta_for(&path);

                if self.active_file.as_deref() == Some(path.as_path()) {
                    self.active_stats = stats;
                    let parsed = parse_document(&content);
                    if let Some(fm) = parsed.frontmatter {
                        if let Some(title) = fm.title.filter(|t| !t.trim().is_empty()) {
                            self.active_title = title;
                        }
                        self.active_status = fm.status;
                        self.active_pov = fm.pov.filter(|s| !s.trim().is_empty());
                        self.active_synopsis = fm.synopsis.filter(|s| !s.trim().is_empty());
                        self.active_notes = fm.notes.filter(|s| !s.trim().is_empty());
                        self.inspector_controls.sync_from_metadata(
                            self.active_status,
                            self.active_pov.as_deref(),
                            self.active_synopsis.as_deref(),
                            self.active_notes.as_deref(),
                        );
                    }
                    self.rebuild_backlinks_and_tags();
                }

                let next_rev = self
                    .scrivenings_dirty
                    .get(&path)
                    .copied()
                    .unwrap_or(0)
                    .wrapping_add(1);
                self.scrivenings_dirty.insert(path.clone(), next_rev);

                let tx = sender.input_sender().clone();
                glib::timeout_add_local_once(Duration::from_secs(2), move || {
                    let _ = tx.send(AppMsg::ScriveningsAutoSaveTick {
                        path,
                        rev: next_rev,
                    });
                });
            }

            AppMsg::ScriveningsAutoSaveTick { path, rev } => {
                if self.scrivenings_dirty.get(&path).copied() == Some(rev) {
                    self.flush_scrivenings_scene(&path, &sender);
                }
            }

            AppMsg::BufferEdited(new_text) => {
                let Some(active_path) = self.active_file.clone() else {
                    return;
                };

                self.active_stats = TextStats::compute(&new_text);

                let parsed = parse_document(&new_text);
                if let Some(fm) = parsed.frontmatter {
                    let pairs = fm.extra_display_pairs();
                    if let Some(title) = fm.title.filter(|t| !t.trim().is_empty()) {
                        self.active_title = title;
                    }
                    self.active_status = fm.status;
                    self.active_pov = fm.pov.filter(|s| !s.trim().is_empty());
                    self.active_synopsis = fm.synopsis.filter(|s| !s.trim().is_empty());
                    self.active_notes = fm.notes.filter(|s| !s.trim().is_empty());
                    self.frontmatter_bar
                        .sync_properties(&pairs, self.active_section, &sender);
                    self.inspector_controls.sync_from_metadata(
                        self.active_status,
                        self.active_pov.as_deref(),
                        self.active_synopsis.as_deref(),
                        self.active_notes.as_deref(),
                    );
                }

                if let Some(vault) = &mut self.vault {
                    vault.update_entry_from_content(&active_path, &new_text);
                }
                self.sync_binder_item_meta_for(&active_path);
                self.rebuild_backlinks_and_tags();

                self.is_dirty = true;
                self.edit_revision = self.edit_revision.wrapping_add(1);
                let scheduled_rev = self.edit_revision;
                let tx = sender.input_sender().clone();

                glib::timeout_add_local_once(Duration::from_secs(2), move || {
                    let _ = tx.send(AppMsg::AutoSaveTick(scheduled_rev));
                });
            }

            AppMsg::AutoSaveTick(scheduled_rev) => {
                if self.is_dirty && self.edit_revision == scheduled_rev {
                    self.flush_all_pending_saves(&sender);
                }
            }

            AppMsg::RequestQuit => {
                if self.flush_all_pending_saves(&sender) {
                    self.main_window.destroy();
                }
            }

            AppMsg::SaveConflictCopy { path, original_local, content, output } => {
                if self.conflict_local_text(&path).as_deref() != Some(original_local.as_str()) {
                    self.notify_toast("The editor changed since this dialog opened. Open the conflict dialog again.");
                    return;
                }
                match loom_core::storage::write_new_file(&output, &content) {
                    Ok(()) => self.notify_toast(&format!("Recovery copy saved: {}", output.display())),
                    Err(err) => self.notify_toast(&format!("Could not save copy (the file must not already exist): {err}")),
                }
            }

            AppMsg::ResolveConflict { path, original_local, disk, merged } => {
                if self.conflict_local_text(&path).as_deref() != Some(original_local.as_str())
                    || !read_text_file(&path).is_ok_and(|text| text == disk) {
                    self.notify_toast("The local or disk version changed since this dialog opened. Try saving again.");
                    return;
                }
                let text = merged.as_deref().unwrap_or(&disk);
                let is_merged = merged.is_some() && text != disk;
                if self.scrivenings_dirty.contains_key(&path) {
                    if let Some(slot) = self.scrivenings.slot_by_path(&path) { slot.editor.sync_text_preserving_cursor(text); }
                    if !is_merged { self.scrivenings_dirty.remove(&path); }
                } else if self.split_dirty && self.split_file.as_deref() == Some(path.as_path()) {
                    self.split_editor.sync_text_preserving_cursor(text);
                    self.split_dirty = is_merged;
                } else {
                    self.editor.sync_text_preserving_cursor(text);
                    self.is_dirty = is_merged;
                }
                self.disk_baselines.insert(path.clone(), disk.clone());
                if let Some(vault) = &mut self.vault { vault.update_entry_from_content(&path, text); }
                self.sync_binder_item_meta_for(&path);
                if self.active_file.as_deref() == Some(path.as_path()) {
                    self.apply_active_metadata_from_vault(&path, &sender);
                }
                self.rebuild_backlinks_and_tags();
                self.notify_toast(if is_merged { "Merged text is in the editor but not saved. Press Ctrl+S." } else { "Disk version loaded." });
            }

            AppMsg::SaveNow => {
                if self.has_any_dirty() && self.flush_all_pending_saves(&sender) {
                    self.notify_toast("All changes saved");
                }
            }

            AppMsg::InspectorMetadataEdited => {
                let (status, pov, synopsis, notes) = self.inspector_controls.read_values();
                self.mutate_active_frontmatter(&sender, move |fm| {
                    fm.status = status;
                    fm.pov = pov;
                    fm.synopsis = synopsis;
                    fm.notes = notes;
                });
                self.refresh_corkboard_if_open(&sender);
            }

            AppMsg::UpsertExtraProperty { key, value } => {
                let clean_key = key.trim().to_string();
                if clean_key.is_empty() {
                    return;
                }
                self.mutate_active_frontmatter(&sender, move |fm| {
                    fm.upsert_extra_property(clean_key, value);
                });
            }

            AppMsg::RemoveExtraProperty(key) => {
                self.mutate_active_frontmatter(&sender, move |fm| {
                    fm.remove_extra_property(&key);
                });
            }

            AppMsg::ToggleQuickSwitcher => {
                if self.vault.is_none() {
                    return;
                }
                if self.quick_switcher.popover.is_visible() {
                    self.quick_switcher.popover.popdown();
                } else {
                    self.quick_switcher.search_entry.set_text("");
                    self.quick_switcher
                        .populate_results(self.vault.as_ref(), "", &sender);
                    self.quick_switcher.popover.popup();
                    self.quick_switcher.search_entry.grab_focus();
                }
            }

            AppMsg::QuickSearchChanged(query) => {
                self.quick_switcher
                    .populate_results(self.vault.as_ref(), &query, &sender);
            }

            AppMsg::RequestRenameChapter => {
                let chapter = self.scrivenings_chapter.clone().or_else(|| {
                    let vault = self.vault.as_ref()?;
                    let entry = vault.entry_by_path(self.active_file.as_deref()?)?;
                    (entry.section == VaultSection::Manuscript).then(|| entry.group.clone())
                });
                let Some(chapter) = chapter else {
                    self.notify_toast(self.locale.tr("Pilih header bab atau buka adegan untuk mengganti nama", "Select a chapter header or open a scene to rename it"));
                    return;
                };
                sender.input(AppMsg::RequestRenameChapterFor(chapter));
            }

            AppMsg::RequestRenameChapterFor(chapter) => {
                if !self.vault.as_ref().is_some_and(|vault| vault.manuscript_chapters().contains(&chapter)) { return; }
                let dialog = gtk::Window::builder()
                    .title(self.locale.tr("Rename Chapter", "Rename Chapter"))
                    .transient_for(&self.main_window).modal(true).default_width(360).build();
                let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
                content.set_margin_top(16);
                content.set_margin_bottom(16);
                content.set_margin_start(16);
                content.set_margin_end(16);
                let entry = gtk::Entry::new();
                entry.set_text(&self.chapter_display(&chapter));
                entry.select_region(0, -1);
                let save = gtk::Button::with_label(self.locale.tr("Save", "Save"));
                save.add_css_class("suggested-action");
                let cancel = gtk::Button::with_label(self.locale.tr("Cancel", "Cancel"));
                let dialog_weak = dialog.downgrade();
                cancel.connect_clicked(move |_| {
                    if let Some(dialog) = dialog_weak.upgrade() { dialog.close(); }
                });
                let keys = gtk::EventControllerKey::new();
                let dialog_weak = dialog.downgrade();
                keys.connect_key_pressed(move |_, key, _, _| {
                    if key == gtk::gdk::Key::Escape {
                        if let Some(dialog) = dialog_weak.upgrade() { dialog.close(); }
                        return glib::Propagation::Stop;
                    }
                    glib::Propagation::Proceed
                });
                dialog.add_controller(keys);
                let tx = sender.input_sender().clone();
                let entry_clone = entry.clone();
                let dialog_weak = dialog.downgrade();
                save.connect_clicked(move |_| {
                    let title = entry_clone.text().to_string();
                    if title.trim().is_empty() { return; }
                    let _ = tx.send(AppMsg::RenameChapter { chapter: chapter.clone(), title });
                    if let Some(dialog) = dialog_weak.upgrade() { dialog.close(); }
                });
                let save_clone = save.clone();
                entry.connect_activate(move |_| save_clone.emit_clicked());
                content.append(&entry);
                let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
                actions.set_halign(gtk::Align::End);
                actions.append(&cancel);
                actions.append(&save);
                content.append(&actions);
                dialog.set_child(Some(&content));
                dialog.present();
                entry.grab_focus();
            }

            AppMsg::RenameChapter { chapter, title } => {
                if !self.flush_all_pending_saves(&sender) { return; }
                self.mark_internal_write();
                let Some(vault) = &mut self.vault else { return; };
                match vault.rename_chapter(&chapter, &title) {
                    Ok(()) => {
                        self.rebuild_binder_lists(&sender);
                        self.refresh_corkboard_if_open(&sender);
                        if self.scrivenings_chapter.as_deref() == Some(chapter.as_str()) {
                            sender.input(AppMsg::OpenChapterScrivenings(chapter));
                        }
                        self.notify_toast(self.locale.tr("Chapter renamed", "Chapter renamed"));
                    }
                    Err(err) => self.notify_toast(&format!("Could not rename chapter: {err}")),
                }
            }

            AppMsg::RequestSceneInChapter(chapter) => {
                let dialog = gtk::Window::builder()
                    .title(format!("Add scene · {}", self.chapter_display(&chapter)))
                    .transient_for(&self.main_window)
                    .modal(true)
                    .default_width(320)
                    .build();
                let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
                content.set_margin_top(16);
                content.set_margin_bottom(16);
                content.set_margin_start(16);
                content.set_margin_end(16);
                let entry = gtk::Entry::new();
                entry.set_placeholder_text(Some("Scene title"));
                let button = gtk::Button::with_label(self.locale.tr("Create Scene", "Create Scene"));
                button.add_css_class("suggested-action");
                let cancel = gtk::Button::with_label(self.locale.tr("Cancel", "Cancel"));
                let dialog_weak = dialog.downgrade();
                cancel.connect_clicked(move |_| {
                    if let Some(dialog) = dialog_weak.upgrade() {
                        dialog.close();
                    }
                });
                let keys = gtk::EventControllerKey::new();
                let dialog_weak = dialog.downgrade();
                keys.connect_key_pressed(move |_, key, _, _| {
                    if key == gtk::gdk::Key::Escape {
                        if let Some(dialog) = dialog_weak.upgrade() {
                            dialog.close();
                        }
                        return glib::Propagation::Stop;
                    }
                    glib::Propagation::Proceed
                });
                dialog.add_controller(keys);
                let tx = sender.input_sender().clone();
                let entry_clone = entry.clone();
                let dialog_weak = dialog.downgrade();
                button.connect_clicked(move |_| {
                    let title = entry_clone.text().to_string();
                    if title.trim().is_empty() { return; }
                    let _ = tx.send(AppMsg::CreateScene { chapter: chapter.clone(), title });
                    if let Some(dialog) = dialog_weak.upgrade() { dialog.close(); }
                });
                let button_clone = button.clone();
                entry.connect_activate(move |_| button_clone.emit_clicked());
                content.append(&entry);
                let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
                actions.set_halign(gtk::Align::End);
                actions.append(&cancel);
                actions.append(&button);
                content.append(&actions);
                dialog.set_child(Some(&content));
                dialog.present();
            }

            AppMsg::CreateChapter(title) => {
                if !self.flush_all_pending_saves(&sender) { return; }
                self.mark_internal_write();
                let Some(vault) = &mut self.vault else { return; };
                match vault.create_chapter(&title) {
                    Ok(new_path) => {
                        self.attach_vault_index_to_editors();
                        self.rebuild_binder_lists(&sender);
                        self.quick_switcher.populate_results(self.vault.as_ref(), "", &sender);
                        self.notify_toast("Chapter added to the end of the manuscript");
                        sender.input(AppMsg::OpenDocument(new_path));
                    }
                    Err(err) => self.notify_toast(&format!("Could not create chapter: {err}")),
                }
            }

            AppMsg::CreateScene { chapter, title } => {
                if !self.flush_all_pending_saves(&sender) { return; }
                self.mark_internal_write();
                let Some(vault) = &mut self.vault else {
                    return;
                };
                match vault.create_scene(Some(&chapter), &title) {
                    Ok(new_path) => {
                        self.attach_vault_index_to_editors();
                        self.rebuild_binder_lists(&sender);
                        self.quick_switcher
                            .populate_results(self.vault.as_ref(), "", &sender);
                        self.notify_toast("Scene created");
                        sender.input(AppMsg::OpenDocument(new_path));
                    }
                    Err(err) => {
                        self.notify_toast(&format!("Could not create scene: {err}"));
                    }
                }
            }

            AppMsg::CreateLoreNote { category, title } => {
                if !self.flush_all_pending_saves(&sender) { return; }
                self.mark_internal_write();
                let Some(vault) = &mut self.vault else {
                    return;
                };
                match vault.create_worldbuilding_note(&category, &title) {
                    Ok(new_path) => {
                        self.attach_vault_index_to_editors();
                        self.rebuild_binder_lists(&sender);
                        self.quick_switcher
                            .populate_results(self.vault.as_ref(), "", &sender);
                        self.notify_toast("Worldbuilding note created");
                        sender.input(AppMsg::OpenDocument(new_path));
                    }
                    Err(err) => {
                        self.notify_toast(&format!("Could not create note: {err}"));
                    }
                }
            }

            AppMsg::FollowOrCreateWikiLink {
                target,
                open_in_split,
            } => {
                if !self.flush_all_pending_saves(&sender) { return; }
                let clean = target.trim();
                if clean.is_empty() {
                    return;
                }

                // Double-check SQLite index first in case the note already exists
                if let Some(existing_path) = self
                    .vault
                    .as_ref()
                    .and_then(|v| v.index.resolve_hover_preview(clean).ok().flatten())
                    .map(|card| card.path)
                {
                    if open_in_split {
                        sender.input(AppMsg::OpenInSplitView(existing_path));
                    } else {
                        sender.input(AppMsg::OpenDocument(existing_path));
                    }
                    return;
                }

                // Parse optional `Kategori/Judul` syntax; default category is `Lore`
                let (category, title) = match clean.rsplit_once('/') {
                    Some((cat, name)) if !cat.trim().is_empty() && !name.trim().is_empty() => {
                        (cat.trim(), name.trim())
                    }
                    _ => ("Lore", clean),
                };

                self.mark_internal_write();
                let res = match &mut self.vault {
                    Some(vault) => vault.create_worldbuilding_note(category, title),
                    None => return,
                };

                match res {
                    Ok(new_path) => {
                        self.attach_vault_index_to_editors();
                        self.rebuild_binder_lists(&sender);
                        self.quick_switcher
                            .populate_results(self.vault.as_ref(), "", &sender);
                        let msg = match self.locale {
                            UiLocale::Id => format!("Catatan baru dibuat: {title}"),
                            UiLocale::En => format!("Created new note: {title}"),
                        };
                        self.notify_toast(&msg);
                        if open_in_split {
                            sender.input(AppMsg::OpenInSplitView(new_path));
                        } else {
                            sender.input(AppMsg::OpenDocument(new_path));
                        }
                    }
                    Err(err) => {
                        self.notify_toast(&format!("Could not create note: {err}"));
                    }
                }
            }

            AppMsg::ReorderManuscript { dragged, target } => {
                if !self.flush_all_pending_saves(&sender) { return; }
                self.mark_internal_write();
                let changed = if let Some(vault) = &mut self.vault {
                    vault.reorder_manuscript_entry(&dragged, &target)
                } else {
                    Ok(false)
                };

                match changed {
                    Ok(true) => {
                        self.rebuild_binder_lists(&sender);
                        self.refresh_corkboard_if_open(&sender);
                        if let Some(ch) = self.scrivenings_chapter.clone() {
                            sender.input(AppMsg::OpenChapterScrivenings(ch));
                        }
                        self.notify_toast(self.locale.tr(
                            "Scene order saved in .loom/project.toml",
                            "Scene order saved to .loom/project.toml",
                        ));
                    }
                    Ok(false) => {}
                    Err(err) => {
                        self.notify_toast(&format!("Could not reorder: {err}"));
                    }
                }
            }

            AppMsg::MoveManuscriptOffset { path, offset } => {
                if !self.flush_all_pending_saves(&sender) { return; }
                self.mark_internal_write();
                let changed = if let Some(vault) = &mut self.vault {
                    vault.move_manuscript_entry_by_offset(&path, offset)
                } else {
                    Ok(false)
                };

                if let Ok(true) = changed {
                    self.rebuild_binder_lists(&sender);
                    self.refresh_corkboard_if_open(&sender);
                    if let Some(ch) = self.scrivenings_chapter.clone() {
                        sender.input(AppMsg::OpenChapterScrivenings(ch));
                    }
                }
            }

            AppMsg::MoveActiveToTrash => {
                if let Some(path) = self.active_file.clone() {
                    sender.input(AppMsg::ConfirmTrashEntry(path));
                }
            }

            AppMsg::ConfirmTrashEntry(path) => {
                let Some(entry) = self.vault.as_ref().and_then(|v| v.entry_by_path(&path)) else { return; };
                let title = format!("Move ‘{}’ to Trash?", entry.display_title);
                confirm_trash(&self.main_window, &title,
                    "The file can be restored from Trash at the bottom of the Binder.",
                    "Move to Trash", AppMsg::TrashEntry(path), &sender);
            }

            AppMsg::ConfirmTrashChapter(chapter) => {
                let count = self.vault.as_ref().map(|v| v.scenes_in_chapter(&chapter).len()).unwrap_or(0);
                let title = format!("Delete chapter ‘{}’?", self.chapter_display(&chapter));
                let description = format!("{count} scenes will be moved to Trash and can be restored individually. Other files in the folder will not be deleted.");
                confirm_trash(&self.main_window, &title, &description, "Move to Trash", AppMsg::TrashChapter(chapter), &sender);
            }

            AppMsg::TrashEntry(target) => {
                if !self.flush_all_pending_saves(&sender) { return; }
                self.mark_internal_write();
                let Some(vault) = &mut self.vault else { return; };
                if vault.entry_by_path(&target).is_none() { return; }
                match vault.move_entry_to_trash(&target) {
                    Ok(rec) => {
                        self.after_trash(&[target], &sender);
                        self.notify_toast(&format!("Moved to Trash: {}", rec.title));
                    }
                    Err(err) => self.notify_toast(&format!("Could not move to Trash: {err}")),
                }
            }

            AppMsg::TrashChapter(chapter) => {
                if !self.flush_all_pending_saves(&sender) { return; }
                self.mark_internal_write();
                let Some(vault) = &mut self.vault else { return; };
                let paths: Vec<PathBuf> = vault.scenes_in_chapter(&chapter).iter().map(|e| e.path.clone()).collect();
                match vault.move_chapter_to_trash(&chapter) {
                    Ok(_) => {
                        self.after_trash(&paths, &sender);
                        self.notify_toast(self.locale.tr("Bab dipindahkan ke Trash", "Chapter moved to Trash"));
                    }
                    Err(err) => {
                        let missing: Vec<_> = paths.into_iter().filter(|path| !path.exists()).collect();
                        self.after_trash(&missing, &sender);
                        self.notify_toast(&format!("Could not move chapter to Trash: {err}"));
                    }
                }
            }

            AppMsg::ConfirmPermanentDelete(id) => {
                let Some(vault) = &self.vault else { return; };
                let Some(record) = vault.list_trash().ok().and_then(|items| items.into_iter().find(|item| item.id == id)) else { return; };
                let title = format!("Permanently delete ‘{}’?", record.title);
                confirm_trash(&self.main_window, &title,
                    "The file will be permanently deleted and cannot be restored from Trash.",
                    "Delete Permanently", AppMsg::PermanentDelete(id), &sender);
            }

            AppMsg::PermanentDelete(id) => {
                let Some(vault) = &self.vault else { return; };
                match vault.permanently_delete_from_trash(&id) {
                    Ok(()) => {
                        self.rebuild_trash_list();
                        self.notify_toast("File permanently deleted from Trash");
                    }
                    Err(err) => {
                        self.rebuild_trash_list();
                        self.notify_toast(&format!("Could not update Trash: {err}"));
                    }
                }
            }

            AppMsg::RestoreFromTrash(trash_id) => {
                if !self.flush_all_pending_saves(&sender) { return; }
                self.mark_internal_write();
                let res = if let Some(vault) = &mut self.vault {
                    vault.restore_from_trash(&trash_id)
                } else {
                    return;
                };

                match res {
                    Ok(restored_path) => {
                        self.rebuild_binder_lists(&sender);
                        self.notify_toast("File restored from Trash");
                        sender.input(AppMsg::OpenDocument(restored_path));
                    }
                    Err(err) => {
                        self.notify_toast(&format!("Could not restore from Trash: {err}"));
                    }
                }
            }

            AppMsg::TakeSnapshot(opt_label) => {
                if !self.flush_all_pending_saves(&sender) { return; }
                self.mark_internal_write();
                let Some(active_path) = self.active_file.clone() else {
                    return;
                };
                let Some(content) = self.active_document_live_text() else {
                    return;
                };

                if let Some(vault) = &mut self.vault {
                    let label = opt_label.unwrap_or_else(|| "Manual Snapshot".to_string());
                    match vault.take_snapshot(&active_path, &content, label) {
                        Ok(rec) => {
                            self.rebuild_snapshots_list();
                            self.notify_toast(&format!("Snapshot saved: {}", rec.label));
                        }
                        Err(err) => {
                            self.notify_toast(&format!("Could not create snapshot: {err}"));
                        }
                    }
                }
            }

            AppMsg::RestoreSnapshot(snapshot_id) => {
                if !self.flush_all_pending_saves(&sender) { return; }
                self.mark_internal_write();
                let Some(active_path) = self.active_file.clone() else {
                    return;
                };
                let current_content = self.active_document_live_text().unwrap_or_default();

                let res = if let Some(vault) = &mut self.vault {
                    vault.restore_snapshot_for(&active_path, &snapshot_id, &current_content)
                } else {
                    return;
                };

                match res {
                    Ok(restored_content) => {
                        self.disk_baselines.insert(active_path.clone(), restored_content.clone());
                        if self.scrivenings_chapter.is_some() {
                            if let Some(slot) = self.scrivenings.slot_by_path(&active_path) {
                                slot.editor.load_text(&restored_content);
                            }
                        } else {
                            self.editor.load_text(&restored_content);
                        }
                        self.apply_active_metadata_from_vault(&active_path, &sender);
                        self.sync_binder_item_meta_for(&active_path);
                        self.notify_toast("Snapshot restored (previous version backed up)");
                    }
                    Err(err) => {
                        self.notify_toast(&format!("Could not restore snapshot: {err}"));
                    }
                }
            }

            AppMsg::UpdateTargets {
                daily_words,
                manuscript_words,
            } => {
                if let Some(vault) = &mut self.vault {
                    match vault.update_writing_targets(daily_words, manuscript_words) {
                        Ok(()) => {
                            self.notify_toast("Writing targets updated");
                        }
                        Err(err) => {
                            self.notify_toast(&format!("Could not save targets: {err}"));
                        }
                    }
                }
            }

            AppMsg::ToggleBinder => {
                self.show_binder = !self.show_binder;
            }

            AppMsg::ToggleInspector => {
                self.show_inspector = !self.show_inspector;
            }

            AppMsg::ToggleDistractionFree => {
                if self.distraction_free {
                    let (prev_binder, prev_inspector) = self.prev_sidebars;
                    self.show_binder = prev_binder;
                    self.show_inspector = prev_inspector;
                    self.distraction_free = false;
                } else {
                    self.prev_sidebars = (self.show_binder, self.show_inspector);
                    self.show_binder = false;
                    self.show_inspector = false;
                    self.distraction_free = true;
                }
                self.apply_typography_css_and_margins();
                if self.scrivenings_chapter.is_none() {
                    self.editor.grab_editor_focus();
                }
            }

            AppMsg::ExitZenMode => {
                if self.distraction_free {
                    sender.input(AppMsg::ToggleDistractionFree);
                }
            }

            AppMsg::ToggleReaderMode => {
                self.reader_mode = !self.reader_mode;
                if self.reader_mode { self.show_corkboard = false; }
                self.apply_all_editor_prefs();
                self.notify_toast(if self.reader_mode { "Reader Mode on — documents are read-only (Ctrl+Shift+R to exit)" } else { "Reader Mode off — editing enabled" });
            }

            AppMsg::ToggleLivePreview => {
                self.live_preview = !self.live_preview;
                self.apply_all_editor_prefs();
                let mode_lbl = if self.live_preview {
                    "Hybrid Live-Preview aktif"
                } else {
                    "Source Mode murni aktif"
                };
                self.notify_toast(mode_lbl);
            }

            AppMsg::ToggleFocusMode => {
                self.focus_mode = !self.focus_mode;
                self.apply_all_editor_prefs();
                let state = if self.focus_mode { "aktif" } else { "nonaktif" };
                self.notify_toast(&format!("Focus Mode {state}"));
            }

            AppMsg::ToggleTypewriterMode => {
                self.typewriter_mode = !self.typewriter_mode;
                self.apply_all_editor_prefs();
                let state = if self.typewriter_mode {
                    "aktif"
                } else {
                    "nonaktif"
                };
                self.notify_toast(&format!("Typewriter Scrolling {state}"));
            }

            AppMsg::ToggleSmartTypography => {
                self.smart_typography = !self.smart_typography;
                self.apply_all_editor_prefs();
                let state = if self.smart_typography {
                    "aktif"
                } else {
                    "nonaktif"
                };
                self.notify_toast(&format!("Smart Typography {state}"));
            }

            AppMsg::SetTheme(theme) => {
                self.theme = theme;
                let style_manager = adw::StyleManager::default();
                match theme {
                    AppTheme::System => {
                        style_manager.set_color_scheme(adw::ColorScheme::Default);
                    }
                    AppTheme::Light | AppTheme::Sepia => {
                        style_manager.set_color_scheme(adw::ColorScheme::ForceLight);
                    }
                    AppTheme::Dark => {
                        style_manager.set_color_scheme(adw::ColorScheme::ForceDark);
                    }
                }
                self.apply_all_editor_prefs();
            }

            AppMsg::SyncEditorColorScheme => {
                self.apply_all_editor_prefs();
            }

            AppMsg::ToggleCorkboard => {
                if self.reader_mode { self.notify_toast("Exit Reader Mode to edit the Corkboard."); return; }
                if self.vault.is_none() {
                    return;
                }
                if !self.flush_all_pending_saves(&sender) { return; }
                self.show_corkboard = !self.show_corkboard;
                if self.show_corkboard {
                    self.refresh_corkboard_if_open(&sender);
                } else if self.scrivenings_chapter.is_none() && self.active_file.is_some() {
                    self.editor.grab_editor_focus();
                }
            }

            AppMsg::OpenChapterCorkboard(chapter) => {
                if self.reader_mode { self.notify_toast("Exit Reader Mode to edit the Corkboard."); return; }
                if self.vault.is_none() {
                    return;
                }
                if !self.flush_all_pending_saves(&sender) { return; }
                self.corkboard_filter = Some(chapter);
                self.show_corkboard = true;
                self.refresh_corkboard_if_open(&sender);
            }

            AppMsg::SetCorkboardFilter(filter) => {
                self.corkboard_filter = filter;
                self.refresh_corkboard_if_open(&sender);
            }

            AppMsg::UpdateCardSynopsis { path, synopsis } => {
                if !self.flush_all_pending_saves(&sender) { return; }
                self.mark_internal_write();
                let Ok(raw) = read_text_file(&path) else {
                    return;
                };
                if self.disk_baselines.get(&path).is_some_and(|baseline| baseline != &raw) {
                    self.notify_toast("File changed outside Loom; synopsis update cancelled.");
                    return;
                }
                let opt_syn = non_empty_trimmed(&synopsis);
                if let Ok(updated) = update_frontmatter_in_raw(&raw, |fm| {
                    fm.synopsis = opt_syn;
                }) {
                    if write_atomic(&path, &updated).is_ok() {
                        self.disk_baselines.insert(path.clone(), updated.clone());
                        if let Some(slot) = self.scrivenings.slot_by_path(&path) {
                            slot.editor.sync_text_preserving_cursor(&updated);
                        }
                        if self.split_file.as_ref() == Some(&path) {
                            self.split_editor.sync_text_preserving_cursor(&updated);
                        }
                        if let Some(vault) = &mut self.vault {
                            vault.update_entry_from_content(&path, &updated);
                        }
                        if self.active_file.as_deref() == Some(path.as_path()) {
                            if self.scrivenings_chapter.is_none() {
                                self.editor.sync_text_preserving_cursor(&updated);
                            }
                            self.apply_active_metadata_from_vault(&path, &sender);
                        }
                    }
                }
            }

            AppMsg::OpenCompilerDialog => {
                if !self.flush_all_pending_saves(&sender) { return; }
                if let Some(vault) = &self.vault {
                    show_compiler_dialog(&self.main_window, vault, self.locale, &sender);
                }
            }

            AppMsg::OpenProjectSettingsDialog => {
                if !self.flush_all_pending_saves(&sender) { return; }
                if let Some(vault) = &self.vault {
                    show_project_settings_dialog(&self.main_window, vault, self.locale, &sender);
                }
            }

            AppMsg::SaveProjectSettings {
                title,
                subtitle,
                author,
                language,
                daily_words,
                manuscript_words,
            } => {
                if let Some(vault) = &mut self.vault {
                    vault.config.book.title = title;
                    vault.config.book.subtitle = subtitle;
                    vault.config.book.author = author;
                    vault.config.book.language = language;
                    vault.config.targets.daily_words = daily_words.max(1);
                    vault.config.targets.manuscript_words = manuscript_words.max(1);
                    match vault.config.save(&vault.root) {
                        Ok(()) => {
                            let msg = self.locale.tr(
                                "Project settings and book metadata saved",
                                "Project settings & book metadata saved",
                            );
                            self.notify_toast(msg);
                        }
                        Err(err) => {
                            self.notify_toast(&format!("Could not save settings: {err}"));
                        }
                    }
                }
            }

            AppMsg::CloseVault => {
                if !self.flush_all_pending_saves(&sender) { return; }
                self.watcher = None;
                self.vault = None;
                self.distraction_free = false;
                self.apply_typography_css_and_margins();
                self.attach_vault_index_to_editors();
                self.scrivenings.clear();
                self.scrivenings_chapter = None;
                self.scrivenings_dirty.clear();
                self.show_corkboard = false;
                self.corkboard_filter = None;
                self.show_split_view = false;
                self.split_file = None;
                self.split_title.clear();
                self.split_dirty = false;
                self.active_file = None;
                self.active_title.clear();
                self.active_group.clear();
                self.active_rel_path.clear();
                self.active_section = None;
                self.active_status = None;
                self.active_pov = None;
                self.active_synopsis = None;
                self.active_notes = None;
                self.active_tags_line.clear();
                self.active_stats = TextStats::default();
                self.backlink_count = 0;
                self.snapshot_count = 0;
                self.trash_count = 0;
                self.is_dirty = false;
                self.manuscript_items.guard().clear();
                self.worldbuilding_items.guard().clear();
                self.backlinks_items.guard().clear();
                self.snapshots_items.guard().clear();
                self.trash_items.guard().clear();
            }

            AppMsg::RunCompileExport {
                options,
                format,
                output_path,
            } => {
                if !self.flush_all_pending_saves(&sender) { return; }
                self.mark_internal_write();
                let Some(vault) = &mut self.vault else {
                    return;
                };

                // Persist updated book metadata back to `.loom/project.toml`
                vault.config.book.title = options.title.clone();
                vault.config.book.subtitle = options.subtitle.clone();
                vault.config.book.author = options.author.clone();
                vault.config.book.language = options.language.clone();
                let _ = vault.config.save(&vault.root);

                match compile_and_export(vault, &options, format, &output_path) {
                    Ok(summary) => {
                        let fname = summary
                            .output_path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("file");
                        let msg = match self.locale {
                            UiLocale::Id => format!(
                                "Ekspor berhasil ({} bab, {} adegan, {} kata) → {}",
                                summary.chapter_count,
                                summary.scene_count,
                                summary.word_count,
                                fname
                            ),
                            UiLocale::En => format!(
                                "Export succeeded ({} ch, {} scenes, {} words) → {}",
                                summary.chapter_count,
                                summary.scene_count,
                                summary.word_count,
                                fname
                            ),
                        };
                        self.notify_toast(&msg);
                    }
                    Err(err) => {
                        self.notify_toast(&format!("Could not export manuscript: {err}"));
                    }
                }
            }

            AppMsg::SetFontFamily(family) => {
                self.appearance.font_family = family;
                self.apply_all_editor_prefs();
                self.persist_appearance();
            }

            AppMsg::AdjustFontSize(delta) => {
                let next = (self.appearance.font_size_pt as i32 + delta).clamp(11, 26) as u32;
                self.appearance.font_size_pt = next;
                self.apply_all_editor_prefs();
                self.persist_appearance();
                self.notify_toast(&format!("Ukuran huruf editor: {next}pt"));
            }

            AppMsg::SetMaxColumnWidth(px) => {
                self.appearance.max_line_width_px = px;
                self.apply_all_editor_prefs();
                self.persist_appearance();
            }

            AppMsg::SetLineSpacing(px) => {
                self.appearance.line_spacing_px = px;
                self.apply_all_editor_prefs();
                self.persist_appearance();
            }

            AppMsg::ShowEditorView => {
                if self.show_corkboard {
                    if !self.flush_all_pending_saves(&sender) { return; }
                    self.show_corkboard = false;
                    if self.scrivenings_chapter.is_none() && self.active_file.is_some() {
                        self.editor.grab_editor_focus();
                    }
                }
            }

            AppMsg::SetInspectorTab(tab) => {
                self.inspector_tab = tab;
            }
        }
    }
}

fn vault_contains(vault: Option<&Vault>, target: &Path) -> bool {
    vault.and_then(|v| v.entry_by_path(target)).is_some()
}
