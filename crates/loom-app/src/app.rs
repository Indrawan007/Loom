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
use crate::compiler_dialog::show_compiler_dialog;
use crate::corkboard::CorkboardView;
use crate::editor::{EditorPrefs, MarkdownEditor, WikiLinkNavAction};
use crate::frontmatter_bar::FrontmatterPropertiesBar;
use crate::i18n::UiLocale;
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
    /// Creates a new Worldbuilding `.md` note inside `Worldbuilding/<category>/`.
    CreateLoreNote { category: String, title: String },
    /// Reorders a Manuscript scene via Drag-and-Drop and saves `.loom/project.toml`.
    ReorderManuscript { dragged: PathBuf, target: PathBuf },
    /// Moves a Manuscript scene up (`-1`) or down (`+1`) within its Chapter.
    MoveManuscriptOffset { path: PathBuf, offset: isize },
    /// Soft-deletes the active document into `.loom/trash/`.
    MoveActiveToTrash,
    /// Restores a soft-deleted document from `.loom/trash/`.
    RestoreFromTrash(String),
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
    /// Toggles Distraction-Free / Zen Mode (`Ctrl+Shift+D`).
    ToggleDistractionFree,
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
    /// Opens a specific Chapter inside the Corkboard view.
    OpenChapterCorkboard(String),
    /// Filters the Corkboard view to a specific Chapter (`Some`) or all Chapters (`None`).
    SetCorkboardFilter(Option<String>),
    /// Saves inline-edited synopsis from a Corkboard index card to YAML Frontmatter.
    UpdateCardSynopsis { path: PathBuf, synopsis: String },
    /// Opens the modal Manuscript Compiler & Book Export dialog (`Ctrl+Shift+E`).
    OpenCompilerDialog,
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
    /// Switches UI display language (`UiLocale::Id` Bahasa Indonesia / `UiLocale::En` English).
    SetLocale(UiLocale),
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
            "— Tanpa Status —",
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
        pov_entry.set_placeholder_text(Some("Mis. Arya Wijaya"));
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
            "Cari adegan, karakter, atau #tag...",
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
            let empty_lbl = gtk::Label::new(Some("Tidak ada catatan yang cocok."));
            empty_lbl.add_css_class("inspector-stat-label");
            self.results_box.append(&empty_lbl);
            return;
        }

        for cand in matches {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 4);

            let open_btn = gtk::Button::new();
            open_btn.add_css_class("flat");
            open_btn.set_hexpand(true);

            let icon = if cand.is_worldbuilding { "🌍" } else { "📄" };
            let text_col = gtk::Box::new(gtk::Orientation::Vertical, 1);
            let title_lbl =
                gtk::Label::new(Some(&format!("{icon} {} ({})", cand.title, cand.group)));
            title_lbl.set_halign(gtk::Align::Start);
            title_lbl.set_ellipsize(gtk::pango::EllipsizeMode::End);
            text_col.append(&title_lbl);

            if let Some(syn) = &cand.synopsis {
                let syn_lbl = gtk::Label::new(Some(syn));
                syn_lbl.set_halign(gtk::Align::Start);
                syn_lbl.set_ellipsize(gtk::pango::EllipsizeMode::End);
                syn_lbl.add_css_class("inspector-stat-label");
                text_col.append(&syn_lbl);
            }
            open_btn.set_child(Some(&text_col));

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
            split_btn.set_tooltip_text(Some("Buka di Split View kanan"));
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
    active_rel_path: String,
    active_section: Option<VaultSection>,
    active_status: Option<SceneStatus>,
    active_pov: Option<String>,
    active_synopsis: Option<String>,
    active_notes: Option<String>,
    active_tags_line: String,
    active_stats: TextStats,
    backlink_count: usize,
    trash_count: usize,

    is_dirty: bool,
    edit_revision: u64,

    show_binder: bool,
    show_inspector: bool,
    distraction_free: bool,
    prev_sidebars: (bool, bool),
    live_preview: bool,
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
            live_preview: self.live_preview,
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
    }

    fn apply_typography_css_and_margins(&self) {
        let size_pt = self.appearance.font_size_pt.clamp(11, 26);
        let family_css = self.appearance.font_family.css_stack();
        let css = format!(
            ".loom-editor-view {{ font-family: {family_css}; font-size: {size_pt}pt; }}\n"
        );
        self.typography_css.load_from_string(&css);

        // Adjust horizontal margins cleanly according to column width preference
        let side_margin = match self.appearance.max_line_width_px {
            w if w <= 640 => 92,
            w if w >= 900 => 28,
            _ => 52,
        };
        self.editor.view.set_left_margin(side_margin);
        self.editor.view.set_right_margin(side_margin);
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

    fn header_title(&self) -> String {
        if self.show_corkboard {
            let scope = self
                .corkboard_filter
                .as_deref()
                .unwrap_or_else(|| self.locale.tr("Seluruh Naskah", "Full Manuscript"));
            format!("🗂 Corkboard — {scope}")
        } else if let Some(chapter) = &self.scrivenings_chapter {
            let dirty_mark = if !self.scrivenings_dirty.is_empty() {
                "● "
            } else {
                ""
            };
            format!("{dirty_mark}📖 {chapter} (Scrivenings)")
        } else if !self.active_title.is_empty() && self.active_file.is_some() {
            if self.is_dirty {
                format!("● {}", self.active_title)
            } else {
                self.active_title.clone()
            }
        } else if let Some(vault) = &self.vault {
            vault.config.book.title.clone()
        } else {
            "Loom".to_string()
        }
    }

    fn header_subtitle(&self) -> String {
        match &self.vault {
            Some(vault) if self.show_corkboard => format!(
                "{} — {}",
                vault.config.book.title,
                self.locale
                    .tr("Papan Kartu Alur Cerita", "Visual Plot Index Cards")
            ),
            Some(vault) if self.scrivenings_chapter.is_some() => format!(
                "{} — Fokus: {}",
                vault.config.book.title,
                if self.active_title.is_empty() {
                    self.locale.tr("Seluruh Bab", "Whole Chapter")
                } else {
                    self.active_title.as_str()
                }
            ),
            Some(vault) if self.active_file.is_some() => {
                format!("{} — {}", vault.config.book.title, self.active_rel_path)
            }
            Some(vault) => vault.root.display().to_string(),
            None => self
                .locale
                .tr(
                    "Editor Novel Markdown Native untuk Linux",
                    "Native Markdown Novel Studio for Linux",
                )
                .to_string(),
        }
    }

    fn save_state_label(&self) -> String {
        if self.active_file.is_none() && self.scrivenings_chapter.is_none() {
            "Tidak ada berkas dibuka".to_string()
        } else if self.has_any_dirty() {
            "● Belum disimpan (Auto-save 2 dtk)...".to_string()
        } else {
            "✓ Tersimpan".to_string()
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

        let mut prev_ms_group: Option<&str> = None;
        let mut prev_wb_group: Option<&str> = None;

        for entry in &vault.entries {
            let is_active = active == Some(entry.path.as_path());
            match entry.section {
                VaultSection::Manuscript => {
                    let show_group_header = prev_ms_group != Some(entry.group.as_str());
                    prev_ms_group = Some(entry.group.as_str());
                    ms_guard.push_back(BinderItemInit {
                        path: entry.path.clone(),
                        title: entry.display_title.clone(),
                        group: entry.group.clone(),
                        show_group_header,
                        is_manuscript: true,
                        words: entry.stats.words,
                        status: entry.status,
                        is_active,
                    });
                }
                VaultSection::Worldbuilding => {
                    let show_group_header = prev_wb_group != Some(entry.group.as_str());
                    prev_wb_group = Some(entry.group.as_str());
                    wb_guard.push_back(BinderItemInit {
                        path: entry.path.clone(),
                        title: entry.display_title.clone(),
                        group: entry.group.clone(),
                        show_group_header,
                        is_manuscript: false,
                        words: entry.stats.words,
                        status: entry.status,
                        is_active,
                    });
                }
            }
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
            let icon = match entry.section {
                VaultSection::Worldbuilding => "🌍",
                VaultSection::Manuscript => "📄",
            };
            let btn = gtk::Button::with_label(&format!(
                "{icon} {} ({})",
                entry.display_title, entry.group
            ));
            btn.add_css_class("flat");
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
        let mut guard = self.snapshots_items.guard();
        guard.clear();

        let (Some(vault), Some(active_path)) = (&self.vault, self.active_file.as_deref()) else {
            return;
        };

        let current_text = self.active_document_live_text().unwrap_or_default();
        let doc_key = vault
            .entry_by_path(active_path)
            .map(|e| e.stable_key())
            .unwrap_or_default();

        if let Ok(records) = vault.snapshots_for(active_path) {
            for rec in records {
                let delta_text = if let Ok(snap_raw) =
                    read_snapshot_content(&vault.root, &doc_key, &rec.id)
                {
                    let diff = summarize_diff(&current_text, &snap_raw);
                    match diff.word_delta.cmp(&0) {
                        std::cmp::Ordering::Equal => "sama".to_string(),
                        std::cmp::Ordering::Greater => format!("+{} kata", diff.word_delta),
                        std::cmp::Ordering::Less => format!("{} kata", diff.word_delta),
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
            let mut ms_guard = self.manuscript_items.guard();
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
            let mut wb_guard = self.worldbuilding_items.guard();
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
            let mut ms_guard = self.manuscript_items.guard();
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
            let mut wb_guard = self.worldbuilding_items.guard();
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
            self.active_rel_path = entry.rel_path.display().to_string();
            self.active_section = Some(entry.section);
            self.active_status = entry.status;
            self.active_pov = entry.pov.clone();
            self.active_synopsis = entry.synopsis.clone();
            self.active_notes = entry.notes.clone();
            self.active_stats = entry.stats;
            extra_pairs = entry.extra_properties.clone();
        }

        self.frontmatter_bar.sync_properties(&extra_pairs, sender);
        self.inspector_controls.sync_from_metadata(
            self.active_status,
            self.active_pov.as_deref(),
            self.active_synopsis.as_deref(),
            self.active_notes.as_deref(),
        );
        self.rebuild_backlinks_and_tags();
        self.rebuild_snapshots_list();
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
                self.mark_internal_write();
                match write_atomic(&path, &text) {
                    Ok(()) => {
                        if let Some(vault) = &mut self.vault {
                            vault.update_entry_from_content(&path, &text);
                            vault.save_daily_progress();
                        }
                        self.apply_active_metadata_from_vault(&path, sender);
                        self.sync_binder_item_meta_for(&path);
                        self.is_dirty = false;
                    }
                    Err(err) => {
                        tracing::error!("Failed saving document: {err}");
                        self.notify_toast(&format!("Gagal menyimpan berkas: {err}"));
                        ok = false;
                    }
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
        self.mark_internal_write();
        match write_atomic(&split_path, &text) {
            Ok(()) => {
                if let Some(vault) = &mut self.vault {
                    vault.update_entry_from_content(&split_path, &text);
                    vault.save_daily_progress();
                }
                self.split_dirty = false;
                self.sync_binder_item_meta_for(&split_path);
                self.rebuild_backlinks_and_tags();
                if self.active_file.as_deref() == Some(split_path.as_path()) && !self.is_dirty {
                    self.editor.sync_text_preserving_cursor(&text);
                }
                true
            }
            Err(err) => {
                self.notify_toast(&format!("Gagal menyimpan berkas Split View: {err}"));
                false
            }
        }
    }

    fn flush_scrivenings_scene(&mut self, path: &Path, sender: &ComponentSender<Self>) -> bool {
        let Some(slot) = self.scrivenings.slot_by_path(path) else {
            self.scrivenings_dirty.remove(path);
            return true;
        };
        let text = slot.editor.current_text();
        self.mark_internal_write();
        match write_atomic(path, &text) {
            Ok(()) => {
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
            Err(err) => {
                self.notify_toast(&format!("Gagal menyimpan adegan: {err}"));
                false
            }
        }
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

fn build_create_popover<F>(
    group_placeholder: &str,
    default_group: &str,
    title_placeholder: &str,
    button_label: &str,
    on_submit: F,
) -> gtk::Popover
where
    F: Fn(String, String) + 'static,
{
    let popover = gtk::Popover::new();
    let container = gtk::Box::new(gtk::Orientation::Vertical, 8);
    container.set_margin_top(10);
    container.set_margin_bottom(10);
    container.set_margin_start(10);
    container.set_margin_end(10);
    container.set_width_request(230);

    let group_entry = gtk::Entry::new();
    group_entry.set_placeholder_text(Some(group_placeholder));
    group_entry.set_text(default_group);

    let title_entry = gtk::Entry::new();
    title_entry.set_placeholder_text(Some(title_placeholder));

    let create_btn = gtk::Button::with_label(button_label);
    create_btn.add_css_class("suggested-action");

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

    container.append(&group_entry);
    container.append(&title_entry);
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
    entry.set_placeholder_text(Some("Label snapshot (mis. Sebelum revisi klimaks)"));

    let btn = gtk::Button::with_label("Simpan Snapshot Lokal");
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

    let daily_lbl = gtk::Label::new(Some("Target Harian (kata):"));
    daily_lbl.set_halign(gtk::Align::Start);
    let daily_entry = gtk::Entry::new();
    daily_entry.set_text("1000");

    let novel_lbl = gtk::Label::new(Some("Target Total Novel (kata):"));
    novel_lbl.set_halign(gtk::Align::Start);
    let novel_entry = gtk::Entry::new();
    novel_entry.set_text("80000");

    let save_btn = gtk::Button::with_label("Simpan Target");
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

fn build_writing_modes_popover(sender: &ComponentSender<App>) -> gtk::Popover {
    let popover = gtk::Popover::new();
    let vbox = gtk::Box::new(gtk::Orientation::Vertical, 4);
    vbox.set_margin_top(8);
    vbox.set_margin_bottom(8);
    vbox.set_margin_start(8);
    vbox.set_margin_end(8);

    let modes = [
        (
            "Toggle Hybrid Live-Preview / Source Mode (Ctrl+M)",
            AppMsg::ToggleLivePreview,
        ),
        ("Toggle Focus Mode (Ctrl+Shift+F)", AppMsg::ToggleFocusMode),
        (
            "Toggle Typewriter Scrolling (Ctrl+Shift+T)",
            AppMsg::ToggleTypewriterMode,
        ),
        (
            "Toggle Smart Typography (— … “ ”)",
            AppMsg::ToggleSmartTypography,
        ),
    ];

    for (label, msg) in modes {
        let btn = gtk::Button::with_label(label);
        btn.add_css_class("flat");
        let tx = sender.input_sender().clone();
        let pop_weak = popover.downgrade();
        btn.connect_clicked(move |_| {
            let _ = tx.send(msg.clone());
            if let Some(pop) = pop_weak.upgrade() {
                pop.popdown();
            }
        });
        vbox.append(&btn);
    }

    vbox.append(&gtk::Separator::new(gtk::Orientation::Horizontal));

    let themes = [
        ("Tema: Ikuti Sistem Linux", AppTheme::System),
        ("Tema: Kertas Bersih (Light)", AppTheme::Light),
        ("Tema: Mode Gelap (Dark)", AppTheme::Dark),
        ("Tema: Kertas Hangat (Sepia)", AppTheme::Sepia),
    ];

    for (label, theme) in themes {
        let btn = gtk::Button::with_label(label);
        btn.add_css_class("flat");
        let tx = sender.input_sender().clone();
        let pop_weak = popover.downgrade();
        btn.connect_clicked(move |_| {
            let _ = tx.send(AppMsg::SetTheme(theme));
            if let Some(pop) = pop_weak.upgrade() {
                pop.popdown();
            }
        });
        vbox.append(&btn);
    }

    vbox.append(&gtk::Separator::new(gtk::Orientation::Horizontal));

    for (label, loc) in [
        ("Bahasa Antarmuka: Indonesia (ID)", UiLocale::Id),
        ("UI Language: English (EN)", UiLocale::En),
    ] {
        let btn = gtk::Button::with_label(label);
        btn.add_css_class("flat");
        let tx = sender.input_sender().clone();
        let pop_weak = popover.downgrade();
        btn.connect_clicked(move |_| {
            let _ = tx.send(AppMsg::SetLocale(loc));
            if let Some(pop) = pop_weak.upgrade() {
                pop.popdown();
            }
        });
        vbox.append(&btn);
    }

    popover.set_child(Some(&vbox));
    popover
}

fn build_typography_popover(sender: &ComponentSender<App>) -> gtk::Popover {
    let popover = gtk::Popover::new();
    let vbox = gtk::Box::new(gtk::Orientation::Vertical, 6);
    vbox.set_margin_top(10);
    vbox.set_margin_bottom(10);
    vbox.set_margin_start(10);
    vbox.set_margin_end(10);
    vbox.set_width_request(250);

    let fam_hdr = gtk::Label::new(Some("JENIS HURUF PROSA"));
    fam_hdr.set_halign(gtk::Align::Start);
    fam_hdr.add_css_class("section-heading");
    vbox.append(&fam_hdr);

    for (lbl, fam) in [
        ("Serif Sastra (Literata / Noto Serif)", EditorFontFamily::Serif),
        ("Sans-Serif Modern (Inter / Cantarell)", EditorFontFamily::Sans),
        ("Monospace Struktural", EditorFontFamily::Monospace),
    ] {
        let btn = gtk::Button::with_label(lbl);
        btn.add_css_class("flat");
        let tx = sender.input_sender().clone();
        btn.connect_clicked(move |_| {
            let _ = tx.send(AppMsg::SetFontFamily(fam));
        });
        vbox.append(&btn);
    }

    vbox.append(&gtk::Separator::new(gtk::Orientation::Horizontal));

    let size_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let size_lbl = gtk::Label::new(Some("Ukuran Huruf"));
    size_lbl.set_hexpand(true);
    size_lbl.set_halign(gtk::Align::Start);
    let btn_smaller = gtk::Button::with_label("A−");
    let btn_larger = gtk::Button::with_label("A+");
    {
        let tx = sender.input_sender().clone();
        btn_smaller.connect_clicked(move |_| {
            let _ = tx.send(AppMsg::AdjustFontSize(-1));
        });
    }
    {
        let tx = sender.input_sender().clone();
        btn_larger.connect_clicked(move |_| {
            let _ = tx.send(AppMsg::AdjustFontSize(1));
        });
    }
    size_row.append(&size_lbl);
    size_row.append(&btn_smaller);
    size_row.append(&btn_larger);
    vbox.append(&size_row);

    vbox.append(&gtk::Separator::new(gtk::Orientation::Horizontal));

    let width_hdr = gtk::Label::new(Some("LEBAR KOLOM & SPASI BARIS"));
    width_hdr.set_halign(gtk::Align::Start);
    width_hdr.add_css_class("section-heading");
    vbox.append(&width_hdr);

    let width_row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    for (lbl, px) in [("Sempit", 620u32), ("Ideal", 760u32), ("Lebar", 940u32)] {
        let b = gtk::Button::with_label(lbl);
        b.set_hexpand(true);
        let tx = sender.input_sender().clone();
        b.connect_clicked(move |_| {
            let _ = tx.send(AppMsg::SetMaxColumnWidth(px));
        });
        width_row.append(&b);
    }
    vbox.append(&width_row);

    let spacing_row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    for (lbl, sp) in [("Rapat", 3u32), ("Nyaman", 6u32), ("Lega", 10u32)] {
        let b = gtk::Button::with_label(lbl);
        b.set_hexpand(true);
        let tx = sender.input_sender().clone();
        b.connect_clicked(move |_| {
            let _ = tx.send(AppMsg::SetLineSpacing(sp));
        });
        spacing_row.append(&b);
    }
    vbox.append(&spacing_row);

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
                    add_top_bar = &adw::HeaderBar {
                        #[wrap(Some)]
                        set_title_widget = &adw::WindowTitle {
                            #[watch]
                            set_title: &model.header_title(),
                            #[watch]
                            set_subtitle: &model.header_subtitle(),
                        },

                        pack_start = &gtk::Button {
                            set_icon_name: "sidebar-show-symbolic",
                            set_tooltip_text: Some("Tampilkan / Sembunyikan Binder (Ctrl+\\)"),
                            #[watch]
                            set_class_active: ("accent", model.show_binder),
                            connect_clicked => AppMsg::ToggleBinder,
                        },

                        pack_start = &gtk::Button {
                            set_icon_name: "folder-open-symbolic",
                            set_tooltip_text: Some("Buka Folder Vault Lokal (Ctrl+O)"),
                            connect_clicked => AppMsg::RequestOpenVaultDialog,
                        },

                        pack_start = &gtk::Button {
                            set_icon_name: "folder-new-symbolic",
                            set_tooltip_text: Some("Buat Vault Proyek Baru..."),
                            connect_clicked => AppMsg::RequestInitVaultDialog,
                        },

                        pack_start = &gtk::MenuButton {
                            set_icon_name: "system-search-symbolic",
                            set_tooltip_text: Some("Quick Switcher — Cari catatan atau #tag (Ctrl+K / Ctrl+P)"),
                            #[watch]
                            set_sensitive: model.vault.is_some(),
                            set_popover: Some(&quick_switcher_pop),
                        },

                        pack_start = &gtk::Button {
                            set_icon_name: "view-grid-symbolic",
                            set_tooltip_text: Some("Corkboard — Papan Kartu Adegan Interaktif (Ctrl+Shift+C)"),
                            #[watch]
                            set_sensitive: model.vault.is_some(),
                            #[watch]
                            set_class_active: ("accent", model.show_corkboard),
                            connect_clicked => AppMsg::ToggleCorkboard,
                        },

                        pack_end = &gtk::Button {
                            set_icon_name: "sidebar-show-right-symbolic",
                            set_tooltip_text: Some("Tampilkan / Sembunyikan Inspektur (Ctrl+Alt+I)"),
                            #[watch]
                            set_class_active: ("accent", model.show_inspector),
                            connect_clicked => AppMsg::ToggleInspector,
                        },

                        pack_end = &gtk::Button {
                            set_icon_name: "document-send-symbolic",
                            set_tooltip_text: Some("The Compiler — Ekspor Buku ke EPUB / PDF / DOCX / MD (Ctrl+Shift+E)"),
                            #[watch]
                            set_sensitive: model.vault.is_some(),
                            connect_clicked => AppMsg::OpenCompilerDialog,
                        },

                        pack_end = &gtk::Button {
                            set_icon_name: "view-dual-symbolic",
                            set_tooltip_text: Some("Split View — Buka lembar referensi di sisi kanan (Ctrl+Shift+\\)"),
                            #[watch]
                            set_class_active: ("accent", model.show_split_view),
                            #[watch]
                            set_sensitive: model.vault.is_some(),
                            connect_clicked => AppMsg::ToggleSplitView,
                        },

                        pack_end = &gtk::Button {
                            set_icon_name: "fullscreen-symbolic",
                            set_tooltip_text: Some("Distraction-Free Mode (Ctrl+Shift+D)"),
                            #[watch]
                            set_class_active: ("suggested-action", model.distraction_free),
                            connect_clicked => AppMsg::ToggleDistractionFree,
                        },

                        pack_end = &gtk::MenuButton {
                            set_icon_name: "font-x-generic-symbolic",
                            set_tooltip_text: Some("Tipografi Editor (Jenis Huruf, Ukuran, Lebar Kolom, Spasi Baris)"),
                            set_popover: Some(&typography_popover),
                        },

                        pack_end = &gtk::MenuButton {
                            set_icon_name: "applications-utilities-symbolic",
                            set_tooltip_text: Some("Mode Menulis, Tema & Bahasa (Live-Preview, Focus, Typewriter, Sepia)"),
                            set_popover: Some(&writing_modes_popover),
                        },

                        pack_end = &gtk::Button {
                            set_icon_name: "document-properties-symbolic",
                            set_tooltip_text: Some("Hybrid Live-Preview / Source Mode (Ctrl+M)"),
                            #[watch]
                            set_class_active: ("accent", model.live_preview),
                            connect_clicked => AppMsg::ToggleLivePreview,
                        },

                        pack_end = &gtk::Button {
                            set_icon_name: "format-justify-center-symbolic",
                            set_tooltip_text: Some("Typewriter Scrolling — kunci baris ketik di tengah layar (Ctrl+Shift+T)"),
                            #[watch]
                            set_class_active: ("accent", model.typewriter_mode),
                            connect_clicked => AppMsg::ToggleTypewriterMode,
                        },

                        pack_end = &gtk::Button {
                            set_icon_name: "view-reveal-symbolic",
                            set_tooltip_text: Some("Focus Mode — redupkan paragraf selain yang aktif (Ctrl+Shift+F)"),
                            #[watch]
                            set_class_active: ("accent", model.focus_mode),
                            connect_clicked => AppMsg::ToggleFocusMode,
                        },

                        pack_end = &gtk::MenuButton {
                            set_icon_name: "camera-photo-symbolic",
                            set_tooltip_text: Some("Ambil Snapshot Versi Adegan (Ctrl+Shift+S)"),
                            #[watch]
                            set_sensitive: model.active_file.is_some(),
                            set_popover: Some(&snapshot_popover),
                        },

                        pack_end = &gtk::Button {
                            set_icon_name: "document-save-symbolic",
                            set_tooltip_text: Some("Simpan Sekarang (Ctrl+S)"),
                            #[watch]
                            set_sensitive: model.has_any_dirty(),
                            connect_clicked => AppMsg::SaveNow,
                        },
                    },

                    #[wrap(Some)]
                    set_content = &gtk::Box {
                        set_orientation: gtk::Orientation::Vertical,
                        set_hexpand: true,
                        set_vexpand: true,

                        // === 3-Column Adaptive Workspace ===
                        gtk::Paned {
                            set_orientation: gtk::Orientation::Horizontal,
                            set_position: 265,
                            set_resize_start_child: false,
                            set_shrink_start_child: false,
                            set_hexpand: true,
                            set_vexpand: true,

                            // COLUMN 1: Left Sidebar — "The Binder"
                            #[wrap(Some)]
                            set_start_child = &gtk::Box {
                                #[watch]
                                set_visible: model.show_binder,
                                set_orientation: gtk::Orientation::Vertical,
                                set_width_request: 245,
                                add_css_class: "binder-sidebar",

                                gtk::Box {
                                    set_orientation: gtk::Orientation::Horizontal,
                                    set_spacing: 6,
                                    set_margin_top: 10,
                                    set_margin_bottom: 6,
                                    set_margin_start: 12,
                                    set_margin_end: 8,

                                    gtk::Label {
                                        #[watch]
                                        set_label: model.vault.as_ref().map(|v| v.config.book.title.as_str()).unwrap_or("THE BINDER"),
                                        set_hexpand: true,
                                        set_halign: gtk::Align::Start,
                                        set_ellipsize: gtk::pango::EllipsizeMode::End,
                                        add_css_class: "heading",
                                    },

                                    gtk::Button {
                                        set_icon_name: "view-refresh-symbolic",
                                        add_css_class: "flat",
                                        set_tooltip_text: Some("Muat ulang daftar berkas & indeks SQLite"),
                                        #[watch]
                                        set_sensitive: model.vault.is_some(),
                                        connect_clicked => AppMsg::ReloadVault,
                                    },
                                },

                                gtk::Separator {
                                    set_orientation: gtk::Orientation::Horizontal,
                                },

                                gtk::ScrolledWindow {
                                    set_hscrollbar_policy: gtk::PolicyType::Never,
                                    set_vexpand: true,

                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Vertical,
                                        set_spacing: 8,
                                        set_margin_top: 10,
                                        set_margin_bottom: 16,
                                        set_margin_start: 10,
                                        set_margin_end: 10,

                                        // Section 1: MANUSCRIPT
                                        gtk::Box {
                                            set_orientation: gtk::Orientation::Horizontal,
                                            set_spacing: 4,

                                            gtk::Label {
                                                set_label: "MANUSCRIPT (NASKAH)",
                                                set_hexpand: true,
                                                set_halign: gtk::Align::Start,
                                                add_css_class: "section-heading",
                                            },

                                            gtk::MenuButton {
                                                set_icon_name: "list-add-symbolic",
                                                add_css_class: "flat",
                                                set_tooltip_text: Some("Tambah Adegan Baru"),
                                                #[watch]
                                                set_sensitive: model.vault.is_some(),
                                                set_popover: Some(&new_scene_popover),
                                            },
                                        },

                                        #[local_ref]
                                        manuscript_box -> gtk::Box {
                                            set_orientation: gtk::Orientation::Vertical,
                                            set_spacing: 2,
                                        },

                                        gtk::Separator {
                                            set_orientation: gtk::Orientation::Horizontal,
                                            set_margin_top: 6,
                                            set_margin_bottom: 4,
                                        },

                                        // Section 2: WORLDBUILDING
                                        gtk::Box {
                                            set_orientation: gtk::Orientation::Horizontal,
                                            set_spacing: 4,

                                            gtk::Label {
                                                set_label: "WORLDBUILDING (LORE)",
                                                set_hexpand: true,
                                                set_halign: gtk::Align::Start,
                                                add_css_class: "section-heading",
                                            },

                                            gtk::MenuButton {
                                                set_icon_name: "list-add-symbolic",
                                                add_css_class: "flat",
                                                set_tooltip_text: Some("Tambah Catatan Karakter / Lokasi / Lore"),
                                                #[watch]
                                                set_sensitive: model.vault.is_some(),
                                                set_popover: Some(&new_lore_popover),
                                            },
                                        },

                                        #[local_ref]
                                        worldbuilding_box -> gtk::Box {
                                            set_orientation: gtk::Orientation::Vertical,
                                            set_spacing: 2,
                                        },
                                    },
                                },

                                gtk::Separator {
                                    set_orientation: gtk::Orientation::Horizontal,
                                },

                                // Binder Footer: `.loom/trash/` Soft-Delete Recovery
                                gtk::Box {
                                    set_orientation: gtk::Orientation::Horizontal,
                                    set_margin_top: 6,
                                    set_margin_bottom: 6,
                                    set_margin_start: 10,
                                    set_margin_end: 10,

                                    gtk::MenuButton {
                                        #[watch]
                                        set_label: &format!("🗑 Trash ({})", model.trash_count),
                                        add_css_class: "flat",
                                        set_hexpand: true,
                                        #[watch]
                                        set_sensitive: model.trash_count > 0,
                                        set_popover: Some(&trash_popover),
                                    },
                                },
                            },

                            // Inner Paned: Center Workspace (Primary + Split View) + Right Inspector
                            #[wrap(Some)]
                            set_end_child = &gtk::Paned {
                                set_orientation: gtk::Orientation::Horizontal,
                                set_position: 780,
                                set_resize_end_child: false,
                                set_shrink_end_child: false,
                                set_hexpand: true,
                                set_vexpand: true,

                                // COLUMN 2: Center Panel (with Optional Split View Reference Pane!)
                                #[wrap(Some)]
                                set_start_child = &gtk::Paned {
                                    set_orientation: gtk::Orientation::Horizontal,
                                    set_position: 430,
                                    set_hexpand: true,
                                    set_vexpand: true,

                                    // Left Half of Center: Primary Fiction / Scrivenings Editor
                                    #[wrap(Some)]
                                    set_start_child = &gtk::Box {
                                        set_orientation: gtk::Orientation::Vertical,
                                        set_hexpand: true,
                                        set_vexpand: true,

                                        // State A: Welcome Screen (No Vault Loaded)
                                        adw::StatusPage {
                                            #[watch]
                                            set_visible: model.center_state() == CenterState::Welcome,
                                            set_vexpand: true,
                                            set_icon_name: Some("accessories-text-editor-symbolic"),
                                            set_title: "Selamat Datang di Loom",
                                            set_description: Some(
                                                "Ruang tulis novel berbasis Markdown (Local-First) untuk Linux.\nBuka folder proyek .md yang sudah ada atau buat struktur Vault baru."
                                            ),

                                            #[wrap(Some)]
                                            set_child = &gtk::Box {
                                                set_orientation: gtk::Orientation::Vertical,
                                                set_spacing: 10,
                                                set_halign: gtk::Align::Center,

                                                gtk::Box {
                                                    set_orientation: gtk::Orientation::Horizontal,
                                                    set_spacing: 10,
                                                    set_halign: gtk::Align::Center,

                                                    gtk::Button {
                                                        set_label: "Buka Folder Vault...",
                                                        add_css_class: "suggested-action",
                                                        add_css_class: "pill",
                                                        connect_clicked => AppMsg::RequestOpenVaultDialog,
                                                    },

                                                    gtk::Button {
                                                        set_label: "Buat Vault Baru...",
                                                        add_css_class: "pill",
                                                        connect_clicked => AppMsg::RequestInitVaultDialog,
                                                    },
                                                },

                                                gtk::Button {
                                                    #[watch]
                                                    set_visible: model.sample_vault_path.is_some(),
                                                    set_label: "Buka Contoh Novel (Sample Vault)",
                                                    add_css_class: "flat",
                                                    set_halign: gtk::Align::Center,
                                                    connect_clicked => AppMsg::OpenSampleVault,
                                                },
                                            },
                                        },

                                        // State B: Vault Open, No Document Selected Yet
                                        adw::StatusPage {
                                            #[watch]
                                            set_visible: model.center_state() == CenterState::EmptyVault,
                                            set_vexpand: true,
                                            set_icon_name: Some("document-edit-symbolic"),
                                            set_title: "Pilih Adegan, Catatan, atau Judul Bab",
                                            set_description: Some(
                                                "Klik berkas .md di Binder untuk mengedit adegan tunggal, atau klik judul Bab (📖) untuk membuka Continuous Mode (Scrivenings)."
                                            ),
                                        },

                                        // State C: Active Single-Scene / Lore Note Editor + Interactive YAML Properties Table
                                        gtk::Box {
                                            #[watch]
                                            set_visible: model.center_state() == CenterState::Editor,
                                            set_orientation: gtk::Orientation::Vertical,
                                            set_hexpand: true,
                                            set_vexpand: true,

                                            #[local_ref]
                                            frontmatter_props_widget -> gtk::Box {},

                                            gtk::ScrolledWindow {
                                                set_hexpand: true,
                                                set_vexpand: true,
                                                set_child: Some(source_view),
                                            },
                                        },

                                        // State D: Continuous Mode (Scrivenings) Multi-Scene Chapter View
                                        gtk::ScrolledWindow {
                                            #[watch]
                                            set_visible: model.center_state() == CenterState::Scrivenings,
                                            set_hexpand: true,
                                            set_vexpand: true,
                                            set_child: Some(scrivenings_container),
                                        },

                                        // State E: Interactive Corkboard Index-Card Board
                                        #[local_ref]
                                        corkboard_container -> gtk::Box {
                                            #[watch]
                                            set_visible: model.center_state() == CenterState::Corkboard,
                                        },
                                    },

                                    // Right Half of Center: Split View Reference Sheet Pane
                                    #[wrap(Some)]
                                    set_end_child = &gtk::Box {
                                        #[watch]
                                        set_visible: model.show_split_view,
                                        set_orientation: gtk::Orientation::Vertical,
                                        set_width_request: 310,
                                        set_hexpand: true,
                                        set_vexpand: true,
                                        add_css_class: "split-view-pane",

                                        gtk::Box {
                                            set_orientation: gtk::Orientation::Horizontal,
                                            set_spacing: 6,
                                            add_css_class: "split-view-header",

                                            gtk::Label {
                                                #[watch]
                                                set_label: &format!(
                                                    "📑 Referensi: {}",
                                                    if model.split_title.is_empty() {
                                                        "Pilih Catatan..."
                                                    } else {
                                                        model.split_title.as_str()
                                                    }
                                                ),
                                                set_hexpand: true,
                                                set_halign: gtk::Align::Start,
                                                set_ellipsize: gtk::pango::EllipsizeMode::End,
                                                add_css_class: "heading",
                                            },

                                            gtk::MenuButton {
                                                set_label: "Pilih Berkas",
                                                add_css_class: "flat",
                                                set_popover: Some(&split_picker_pop),
                                            },

                                            gtk::Button {
                                                set_icon_name: "window-close-symbolic",
                                                add_css_class: "flat",
                                                set_tooltip_text: Some("Tutup Split View"),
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

                                // COLUMN 3: Right Sidebar — Interactive Inspector, Backlinks, Snapshots & Goals
                                #[wrap(Some)]
                                set_end_child = &gtk::Box {
                                    #[watch]
                                    set_visible: model.show_inspector,
                                    set_orientation: gtk::Orientation::Vertical,
                                    set_width_request: 290,
                                    add_css_class: "inspector-sidebar",

                                    gtk::Box {
                                        set_orientation: gtk::Orientation::Horizontal,
                                        set_margin_top: 12,
                                        set_margin_bottom: 8,
                                        set_margin_start: 14,
                                        set_margin_end: 14,

                                        gtk::Label {
                                            set_label: "INSPEKTUR & KONTEKS",
                                            set_hexpand: true,
                                            set_halign: gtk::Align::Start,
                                            add_css_class: "section-heading",
                                        },
                                    },

                                    gtk::Separator {
                                        set_orientation: gtk::Orientation::Horizontal,
                                    },

                                    gtk::ScrolledWindow {
                                        set_hscrollbar_policy: gtk::PolicyType::Never,
                                        set_vexpand: true,

                                        gtk::Box {
                                            set_orientation: gtk::Orientation::Vertical,
                                            set_spacing: 12,
                                            set_margin_top: 12,
                                            set_margin_bottom: 18,
                                            set_margin_start: 12,
                                            set_margin_end: 12,

                                            // 1. Document Header & Editable Status / POV / Tags Card
                                            gtk::Box {
                                                set_orientation: gtk::Orientation::Vertical,
                                                set_spacing: 6,
                                                add_css_class: "inspector-card",

                                                gtk::Label {
                                                    #[watch]
                                                    set_label: if model.active_file.is_some() {
                                                        model.active_title.as_str()
                                                    } else {
                                                        "Belum ada berkas aktif"
                                                    },
                                                    set_halign: gtk::Align::Start,
                                                    set_wrap: true,
                                                    add_css_class: "heading",
                                                },

                                                gtk::Label {
                                                    #[watch]
                                                    set_visible: model.active_file.is_some(),
                                                    #[watch]
                                                    set_label: &model.active_rel_path,
                                                    set_halign: gtk::Align::Start,
                                                    set_wrap: true,
                                                    add_css_class: "inspector-stat-label",
                                                },

                                                gtk::Label {
                                                    #[watch]
                                                    set_visible: !model.active_tags_line.is_empty(),
                                                    #[watch]
                                                    set_label: &model.active_tags_line,
                                                    set_halign: gtk::Align::Start,
                                                    set_wrap: true,
                                                },

                                                gtk::Box {
                                                    #[watch]
                                                    set_visible: model.active_file.is_some(),
                                                    set_orientation: gtk::Orientation::Vertical,
                                                    set_spacing: 4,
                                                    set_margin_top: 4,

                                                    gtk::Label {
                                                        set_label: "Status Draf",
                                                        set_halign: gtk::Align::Start,
                                                        add_css_class: "inspector-stat-label",
                                                    },

                                                    #[local_ref]
                                                    status_dropdown -> gtk::DropDown {},

                                                    gtk::Label {
                                                        set_label: "Sudut Pandang (POV)",
                                                        set_halign: gtk::Align::Start,
                                                        set_margin_top: 4,
                                                        add_css_class: "inspector-stat-label",
                                                    },

                                                    #[local_ref]
                                                    pov_entry -> gtk::Entry {},
                                                },
                                            },

                                            // 2. Backlinks (Tautan Balik `[[WikiLinks]]`) Card
                                            gtk::Box {
                                                #[watch]
                                                set_visible: model.active_file.is_some(),
                                                set_orientation: gtk::Orientation::Vertical,
                                                set_spacing: 6,
                                                add_css_class: "inspector-card",

                                                gtk::Label {
                                                    #[watch]
                                                    set_label: &format!("BACKLINKS / DISEBUTKAN DI ({})", model.backlink_count),
                                                    set_halign: gtk::Align::Start,
                                                    add_css_class: "section-heading",
                                                },

                                                gtk::Label {
                                                    #[watch]
                                                    set_visible: model.backlink_count == 0,
                                                    set_label: "Belum ada tautan [[WikiLink]] yang merujuk ke berkas ini.",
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

                                            // 3. Interactive Editable Synopsis Card
                                            gtk::Box {
                                                #[watch]
                                                set_visible: model.active_file.is_some(),
                                                set_orientation: gtk::Orientation::Vertical,
                                                set_spacing: 6,
                                                add_css_class: "inspector-card",

                                                gtk::Label {
                                                    set_label: "SINOPSIS ADEGAN",
                                                    set_halign: gtk::Align::Start,
                                                    add_css_class: "section-heading",
                                                },

                                                #[local_ref]
                                                synopsis_view -> gtk::TextView {},
                                            },

                                            // 4. Interactive Author Notes Card
                                            gtk::Box {
                                                #[watch]
                                                set_visible: model.active_file.is_some(),
                                                set_orientation: gtk::Orientation::Vertical,
                                                set_spacing: 6,
                                                add_css_class: "inspector-card",

                                                gtk::Label {
                                                    set_label: "CATATAN PENULIS (TIDAK DICETAK)",
                                                    set_halign: gtk::Align::Start,
                                                    add_css_class: "section-heading",
                                                },

                                                #[local_ref]
                                                notes_view -> gtk::TextView {},
                                            },

                                            // 5. Active Document Word Count Card
                                            gtk::Box {
                                                set_orientation: gtk::Orientation::Vertical,
                                                set_spacing: 8,
                                                add_css_class: "inspector-card",

                                                gtk::Label {
                                                    set_label: "STATISTIK BERKAS AKTIF",
                                                    set_halign: gtk::Align::Start,
                                                    add_css_class: "section-heading",
                                                },

                                                gtk::Box {
                                                    set_orientation: gtk::Orientation::Horizontal,
                                                    set_spacing: 16,
                                                    set_homogeneous: true,

                                                    gtk::Box {
                                                        set_orientation: gtk::Orientation::Vertical,
                                                        gtk::Label {
                                                            #[watch]
                                                            set_label: &format!("{}", model.active_stats.words),
                                                            set_halign: gtk::Align::Start,
                                                            add_css_class: "inspector-stat-value",
                                                        },
                                                        gtk::Label {
                                                            set_label: "Kata",
                                                            set_halign: gtk::Align::Start,
                                                            add_css_class: "inspector-stat-label",
                                                        },
                                                    },

                                                    gtk::Box {
                                                        set_orientation: gtk::Orientation::Vertical,
                                                        gtk::Label {
                                                            #[watch]
                                                            set_label: &format!("{}", model.active_stats.paragraphs),
                                                            set_halign: gtk::Align::Start,
                                                            add_css_class: "inspector-stat-value",
                                                        },
                                                        gtk::Label {
                                                            set_label: "Paragraf",
                                                            set_halign: gtk::Align::Start,
                                                            add_css_class: "inspector-stat-label",
                                                        },
                                                    },
                                                },

                                                gtk::Box {
                                                    set_orientation: gtk::Orientation::Horizontal,
                                                    set_spacing: 16,
                                                    set_homogeneous: true,

                                                    gtk::Box {
                                                        set_orientation: gtk::Orientation::Vertical,
                                                        gtk::Label {
                                                            #[watch]
                                                            set_label: &format!("{}", model.active_stats.chars),
                                                            set_halign: gtk::Align::Start,
                                                            add_css_class: "inspector-stat-value",
                                                        },
                                                        gtk::Label {
                                                            set_label: "Karakter",
                                                            set_halign: gtk::Align::Start,
                                                            add_css_class: "inspector-stat-label",
                                                        },
                                                    },

                                                    gtk::Box {
                                                        set_orientation: gtk::Orientation::Vertical,
                                                        gtk::Label {
                                                            #[watch]
                                                            set_label: &format!("~{} mnt", model.active_stats.reading_minutes),
                                                            set_halign: gtk::Align::Start,
                                                            add_css_class: "inspector-stat-value",
                                                        },
                                                        gtk::Label {
                                                            set_label: "Estimasi Baca",
                                                            set_halign: gtk::Align::Start,
                                                            add_css_class: "inspector-stat-label",
                                                        },
                                                    },
                                                },
                                            },

                                            // 6. Daily Writing Goal & Manuscript Progress Card
                                            gtk::Box {
                                                #[watch]
                                                set_visible: model.vault.is_some(),
                                                set_orientation: gtk::Orientation::Vertical,
                                                set_spacing: 8,
                                                add_css_class: "inspector-card",

                                                gtk::Box {
                                                    set_orientation: gtk::Orientation::Horizontal,
                                                    gtk::Label {
                                                        set_label: "TARGET HARIAN & NASKAH",
                                                        set_hexpand: true,
                                                        set_halign: gtk::Align::Start,
                                                        add_css_class: "section-heading",
                                                    },
                                                    gtk::MenuButton {
                                                        set_icon_name: "emblem-system-symbolic",
                                                        add_css_class: "flat",
                                                        set_tooltip_text: Some("Atur Target Kata Harian & Novel"),
                                                        set_popover: Some(&targets_popover),
                                                    },
                                                },

                                                gtk::Label {
                                                    #[watch]
                                                    set_label: &format!(
                                                        "Hari Ini: {} / {} kata",
                                                        model.daily_progress().words_today,
                                                        model.daily_progress().daily_goal
                                                    ),
                                                    set_halign: gtk::Align::Start,
                                                },

                                                gtk::ProgressBar {
                                                    #[watch]
                                                    set_fraction: model.daily_progress().fraction,
                                                },

                                                gtk::Label {
                                                    #[watch]
                                                    set_label: &format!(
                                                        "Total Novel: {} / {} kata",
                                                        model.manuscript_total_words(),
                                                        model.manuscript_goal_words()
                                                    ),
                                                    set_halign: gtk::Align::Start,
                                                    set_margin_top: 4,
                                                },

                                                gtk::ProgressBar {
                                                    #[watch]
                                                    set_fraction: model.manuscript_goal_fraction(),
                                                },
                                            },

                                            // 7. Local Snapshots History Card
                                            gtk::Box {
                                                #[watch]
                                                set_visible: model.active_file.is_some(),
                                                set_orientation: gtk::Orientation::Vertical,
                                                set_spacing: 8,
                                                add_css_class: "inspector-card",

                                                gtk::Box {
                                                    set_orientation: gtk::Orientation::Horizontal,
                                                    gtk::Label {
                                                        set_label: "SNAPSHOT LOKAL",
                                                        set_hexpand: true,
                                                        set_halign: gtk::Align::Start,
                                                        add_css_class: "section-heading",
                                                    },
                                                    gtk::Button {
                                                        set_label: "+ Ambil",
                                                        add_css_class: "flat",
                                                        set_tooltip_text: Some("Simpan snapshot cepat (Ctrl+Shift+S)"),
                                                        connect_clicked => AppMsg::TakeSnapshot(None),
                                                    },
                                                },

                                                #[local_ref]
                                                snapshots_box -> gtk::Box {
                                                    set_orientation: gtk::Orientation::Vertical,
                                                    set_spacing: 4,
                                                },
                                            },

                                            // 8. Soft-Delete to `.loom/trash/`
                                            gtk::Button {
                                                #[watch]
                                                set_visible: model.active_file.is_some(),
                                                set_label: "🗑 Pindahkan Berkas ke Trash",
                                                add_css_class: "destructive-action",
                                                connect_clicked => AppMsg::MoveActiveToTrash,
                                            },
                                        },
                                    },
                                },
                            },
                        },

                        // === Bottom Real-Time Status Bar ===
                        gtk::Box {
                            set_orientation: gtk::Orientation::Horizontal,
                            set_spacing: 14,
                            add_css_class: "loom-statusbar",

                            gtk::Label {
                                #[watch]
                                set_label: &model.save_state_label(),
                                set_halign: gtk::Align::Start,
                                add_css_class: "statusbar-metric",
                            },

                            gtk::Label {
                                #[watch]
                                set_label: &format!(
                                    "{}{}{}{}",
                                    if model.live_preview { "[LivePreview] " } else { "[Source] " },
                                    if model.focus_mode { "[Focus] " } else { "" },
                                    if model.typewriter_mode { "[Typewriter] " } else { "" },
                                    if model.smart_typography { "[SmartTypo]" } else { "" }
                                ),
                                add_css_class: "statusbar-metric",
                            },

                            gtk::Label {
                                set_hexpand: true,
                            },

                            gtk::Label {
                                #[watch]
                                set_visible: model.active_file.is_some(),
                                #[watch]
                                set_label: &format!(
                                    "Adegan: {} kata  •  {} karakter",
                                    model.active_stats.words,
                                    model.active_stats.chars
                                ),
                                add_css_class: "statusbar-metric",
                            },

                            gtk::Label {
                                #[watch]
                                set_visible: model.vault.is_some(),
                                #[watch]
                                set_label: &format!(
                                    "Hari ini: {}/{}  •  Novel: {} kata",
                                    model.daily_progress().words_today,
                                    model.daily_progress().daily_goal,
                                    model.manuscript_total_words()
                                ),
                                add_css_class: "statusbar-metric",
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
                let _ = tx_close.send(AppMsg::SaveNow);
                glib::Propagation::Proceed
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
            });

        let new_scene_popover = {
            let tx = sender.input_sender().clone();
            build_create_popover(
                "Folder Bab (mis. Bab-01)",
                "Bab-01",
                "Judul adegan baru...",
                "Buat Adegan",
                move |chapter, title| {
                    let _ = tx.send(AppMsg::CreateScene { chapter, title });
                },
            )
        };

        let new_lore_popover = {
            let tx = sender.input_sender().clone();
            build_create_popover(
                "Kategori (Characters / Locations / Lore)",
                "Characters",
                "Nama karakter / lokasi...",
                "Buat Catatan",
                move |category, title| {
                    let _ = tx.send(AppMsg::CreateLoreNote { category, title });
                },
            )
        };

        let writing_modes_popover = build_writing_modes_popover(&sender);
        let typography_popover = build_typography_popover(&sender);
        let snapshot_popover = build_snapshot_popover(&sender);
        let targets_popover = build_targets_popover(&sender);

        let trash_popover = {
            let pop = gtk::Popover::new();
            let scroller = gtk::ScrolledWindow::new();
            scroller.set_hscrollbar_policy(gtk::PolicyType::Never);
            scroller.set_min_content_width(260);
            scroller.set_min_content_height(180);
            let trash_widget = trash_items.widget();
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
            active_rel_path: String::new(),
            active_section: None,
            active_status: None,
            active_pov: None,
            active_synopsis: None,
            active_notes: None,
            active_tags_line: String::new(),
            active_stats: TextStats::default(),
            backlink_count: 0,
            trash_count: 0,
            is_dirty: false,
            edit_revision: 0,
            show_binder: true,
            show_inspector: true,
            distraction_free: false,
            prev_sidebars: (true, true),
            live_preview: true,
            focus_mode: false,
            typewriter_mode: false,
            smart_typography: true,
            appearance: EditorAppearance::default(),
            locale: UiLocale::Id,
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
                    .title("Buka Folder Vault Loom")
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
                    .title("Pilih Folder untuk Vault Novel Baru")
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
                self.flush_all_pending_saves(&sender);
                self.scrivenings.clear();
                self.scrivenings_chapter = None;
                self.show_split_view = false;
                self.split_file = None;

                let book_title = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("Novel Baru")
                    .to_string();

                match Vault::init_new(&path, &book_title) {
                    Ok(vault) => {
                        let first_doc = vault.entries.first().map(|e| e.path.clone());
                        self.vault = Some(vault);
                        self.attach_vault_index_to_editors();
                        self.start_vault_watcher(&sender);
                        self.active_file = None;
                        self.is_dirty = false;
                        self.rebuild_binder_lists(&sender);
                        self.quick_switcher
                            .populate_results(self.vault.as_ref(), "", &sender);
                        self.notify_toast("Struktur Vault baru berhasil dibuat");
                        if let Some(doc) = first_doc {
                            sender.input(AppMsg::OpenDocument(doc));
                        }
                    }
                    Err(err) => {
                        self.notify_toast(&format!("Gagal membuat Vault: {err}"));
                    }
                }
            }

            AppMsg::LoadVault(path) => {
                self.flush_all_pending_saves(&sender);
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
                        self.appearance = loaded_appearance;
                        self.locale = UiLocale::from_code(&self.appearance.ui_locale);
                        self.apply_all_editor_prefs();
                        self.attach_vault_index_to_editors();
                        self.start_vault_watcher(&sender);
                        self.active_file = None;
                        self.active_title.clear();
                        self.active_rel_path.clear();
                        self.active_section = None;
                        self.active_status = None;
                        self.active_pov = None;
                        self.active_synopsis = None;
                        self.active_notes = None;
                        self.active_tags_line.clear();
                        self.active_stats = TextStats::default();
                        self.backlink_count = 0;
                        self.is_dirty = false;

                        self.rebuild_binder_lists(&sender);
                        self.quick_switcher
                            .populate_results(self.vault.as_ref(), "", &sender);
                        self.notify_toast(&format!("Vault dibuka: {title}"));

                        if let Some(doc) = first_doc {
                            sender.input(AppMsg::OpenDocument(doc));
                        }
                    }
                    Err(err) => {
                        self.notify_toast(&format!("Gagal membuka Vault: {err}"));
                    }
                }
            }

            AppMsg::ReloadVault => {
                self.flush_all_pending_saves(&sender);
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
                            self.notify_toast("Indeks SQLite & daftar berkas diperbarui");
                        }
                        Err(err) => {
                            self.notify_toast(&format!("Gagal memuat ulang: {err}"));
                        }
                    }
                }
            }

            AppMsg::ExternalFilesChanged(changed_paths) => {
                let Some(vault) = &mut self.vault else {
                    return;
                };
                if vault.reload().is_ok() {
                    self.attach_vault_index_to_editors();
                    self.rebuild_binder_lists(&sender);

                    // Reload active file cleanly if it was modified externally and has no unsaved local edits
                    if let Some(active) = self.active_file.clone() {
                        let affected = changed_paths.iter().any(|p| p == &active);
                        if affected {
                            if !self.is_dirty && self.scrivenings_chapter.is_none() {
                                if let Ok(disk_raw) = read_text_file(&active) {
                                    self.editor.sync_text_preserving_cursor(&disk_raw);
                                }
                            } else {
                                self.notify_toast(
                                    "Berkas aktif dimodifikasi dari luar aplikasi (perubahan lokal dipertahankan)",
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

                self.flush_all_pending_saves(&sender);
                self.show_corkboard = false;
                self.scrivenings.clear();
                self.scrivenings_chapter = None;

                match read_text_file(&path) {
                    Ok(content) => {
                        self.editor.load_text(&content);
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
                        self.notify_toast(&format!("Gagal membaca berkas: {err}"));
                    }
                }
            }

            AppMsg::OpenInSplitView(path) => {
                self.flush_split_document();
                match read_text_file(&path) {
                    Ok(content) => {
                        self.split_editor.load_text(&content);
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
                        self.notify_toast(&format!("Gagal membuka di Split View: {err}"));
                    }
                }
            }

            AppMsg::ToggleSplitView => {
                if self.show_split_view {
                    self.flush_split_document();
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
                self.flush_split_document();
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
                self.flush_all_pending_saves(&sender);
                self.show_corkboard = false;
                let prefs = self.current_editor_prefs();

                let first_scene_path = {
                    let Some(vault) = &self.vault else {
                        return;
                    };
                    let scenes = vault.scenes_in_chapter(&chapter_group);
                    if scenes.is_empty() {
                        self.notify_toast("Bab ini belum memiliki berkas adegan");
                        return;
                    }
                    let first = scenes[0].path.clone();
                    self.scrivenings.load_chapter(
                        &chapter_group,
                        &scenes,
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
                    self.frontmatter_bar.sync_properties(&pairs, &sender);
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

            AppMsg::SaveNow => {
                if self.has_any_dirty() && self.flush_all_pending_saves(&sender) {
                    self.notify_toast("Seluruh perubahan disimpan");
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

            AppMsg::CreateScene { chapter, title } => {
                self.flush_all_pending_saves(&sender);
                self.mark_internal_write();
                let Some(vault) = &mut self.vault else {
                    return;
                };
                match vault.create_scene(Some(&chapter), &title) {
                    Ok(new_path) => {
                        self.rebuild_binder_lists(&sender);
                        self.notify_toast("Adegan baru dibuat");
                        sender.input(AppMsg::OpenDocument(new_path));
                    }
                    Err(err) => {
                        self.notify_toast(&format!("Gagal membuat adegan: {err}"));
                    }
                }
            }

            AppMsg::CreateLoreNote { category, title } => {
                self.flush_all_pending_saves(&sender);
                self.mark_internal_write();
                let Some(vault) = &mut self.vault else {
                    return;
                };
                match vault.create_worldbuilding_note(&category, &title) {
                    Ok(new_path) => {
                        self.rebuild_binder_lists(&sender);
                        self.notify_toast("Catatan worldbuilding dibuat");
                        sender.input(AppMsg::OpenDocument(new_path));
                    }
                    Err(err) => {
                        self.notify_toast(&format!("Gagal membuat catatan: {err}"));
                    }
                }
            }

            AppMsg::ReorderManuscript { dragged, target } => {
                self.flush_all_pending_saves(&sender);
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
                            "Urutan adegan disimpan di .loom/project.toml",
                            "Scene order saved to .loom/project.toml",
                        ));
                    }
                    Ok(false) => {}
                    Err(err) => {
                        self.notify_toast(&format!("Gagal mengubah urutan: {err}"));
                    }
                }
            }

            AppMsg::MoveManuscriptOffset { path, offset } => {
                self.flush_all_pending_saves(&sender);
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
                self.flush_all_pending_saves(&sender);
                self.mark_internal_write();
                let Some(target) = self.active_file.clone() else {
                    return;
                };
                let res = if let Some(vault) = &mut self.vault {
                    vault.move_entry_to_trash(&target)
                } else {
                    return;
                };

                match res {
                    Ok(rec) => {
                        self.scrivenings.clear();
                        self.scrivenings_chapter = None;
                        self.active_file = None;
                        self.active_stats = TextStats::default();
                        self.backlink_count = 0;
                        self.rebuild_binder_lists(&sender);
                        self.backlinks_items.guard().clear();
                        self.snapshots_items.guard().clear();
                        self.notify_toast(&format!("Dipindahkan ke Trash: {}", rec.title));
                    }
                    Err(err) => {
                        self.notify_toast(&format!("Gagal memindahkan ke Trash: {err}"));
                    }
                }
            }

            AppMsg::RestoreFromTrash(trash_id) => {
                self.flush_all_pending_saves(&sender);
                self.mark_internal_write();
                let res = if let Some(vault) = &mut self.vault {
                    vault.restore_from_trash(&trash_id)
                } else {
                    return;
                };

                match res {
                    Ok(restored_path) => {
                        self.rebuild_binder_lists(&sender);
                        self.notify_toast("Berkas berhasil dipulihkan dari Trash");
                        sender.input(AppMsg::OpenDocument(restored_path));
                    }
                    Err(err) => {
                        self.notify_toast(&format!("Gagal memulihkan dari Trash: {err}"));
                    }
                }
            }

            AppMsg::TakeSnapshot(opt_label) => {
                self.flush_all_pending_saves(&sender);
                self.mark_internal_write();
                let Some(active_path) = self.active_file.clone() else {
                    return;
                };
                let Some(content) = self.active_document_live_text() else {
                    return;
                };

                if let Some(vault) = &mut self.vault {
                    let _ = vault.ensure_entry_ulid(&active_path);
                    let label = opt_label.unwrap_or_else(|| "Snapshot Manual".to_string());
                    match vault.take_snapshot(&active_path, &content, label) {
                        Ok(rec) => {
                            self.rebuild_snapshots_list();
                            self.notify_toast(&format!("Snapshot disimpan: {}", rec.label));
                        }
                        Err(err) => {
                            self.notify_toast(&format!("Gagal membuat snapshot: {err}"));
                        }
                    }
                }
            }

            AppMsg::RestoreSnapshot(snapshot_id) => {
                self.flush_all_pending_saves(&sender);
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
                        if self.scrivenings_chapter.is_some() {
                            if let Some(slot) = self.scrivenings.slot_by_path(&active_path) {
                                slot.editor.load_text(&restored_content);
                            }
                        } else {
                            self.editor.load_text(&restored_content);
                        }
                        self.apply_active_metadata_from_vault(&active_path, &sender);
                        self.sync_binder_item_meta_for(&active_path);
                        self.notify_toast("Snapshot dipulihkan (versi sebelumnya telah di-backup)");
                    }
                    Err(err) => {
                        self.notify_toast(&format!("Gagal memulihkan snapshot: {err}"));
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
                            self.notify_toast("Target penulisan diperbarui");
                        }
                        Err(err) => {
                            self.notify_toast(&format!("Gagal menyimpan target: {err}"));
                        }
                    }
                }
            }

            AppMsg::ToggleBinder => {
                self.show_binder = !self.show_binder;
                self.distraction_free = !self.show_binder && !self.show_inspector;
            }

            AppMsg::ToggleInspector => {
                self.show_inspector = !self.show_inspector;
                self.distraction_free = !self.show_binder && !self.show_inspector;
            }

            AppMsg::ToggleDistractionFree => {
                if self.distraction_free {
                    let (prev_binder, prev_inspector) = self.prev_sidebars;
                    self.show_binder = prev_binder || !prev_inspector;
                    self.show_inspector = prev_inspector;
                    self.distraction_free = false;
                } else {
                    self.prev_sidebars = (self.show_binder, self.show_inspector);
                    self.show_binder = false;
                    self.show_inspector = false;
                    self.distraction_free = true;
                }
                if self.scrivenings_chapter.is_none() {
                    self.editor.grab_editor_focus();
                }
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
                if self.vault.is_none() {
                    return;
                }
                self.flush_all_pending_saves(&sender);
                self.show_corkboard = !self.show_corkboard;
                if self.show_corkboard {
                    self.refresh_corkboard_if_open(&sender);
                } else if self.scrivenings_chapter.is_none() && self.active_file.is_some() {
                    self.editor.grab_editor_focus();
                }
            }

            AppMsg::OpenChapterCorkboard(chapter) => {
                if self.vault.is_none() {
                    return;
                }
                self.flush_all_pending_saves(&sender);
                self.corkboard_filter = Some(chapter);
                self.show_corkboard = true;
                self.refresh_corkboard_if_open(&sender);
            }

            AppMsg::SetCorkboardFilter(filter) => {
                self.corkboard_filter = filter;
                self.refresh_corkboard_if_open(&sender);
            }

            AppMsg::UpdateCardSynopsis { path, synopsis } => {
                self.flush_all_pending_saves(&sender);
                self.mark_internal_write();
                let Ok(raw) = read_text_file(&path) else {
                    return;
                };
                let opt_syn = non_empty_trimmed(&synopsis);
                if let Ok(updated) = update_frontmatter_in_raw(&raw, |fm| {
                    fm.synopsis = opt_syn;
                }) {
                    if write_atomic(&path, &updated).is_ok() {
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
                self.flush_all_pending_saves(&sender);
                if let Some(vault) = &self.vault {
                    show_compiler_dialog(&self.main_window, vault, self.locale, &sender);
                }
            }

            AppMsg::RunCompileExport {
                options,
                format,
                output_path,
            } => {
                self.flush_all_pending_saves(&sender);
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
                            .unwrap_or("berkas");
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
                        self.notify_toast(&format!("Gagal mengekspor naskah: {err}"));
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

            AppMsg::SetLocale(locale) => {
                self.locale = locale;
                self.persist_appearance();
                self.refresh_corkboard_if_open(&sender);
                let msg = locale.tr(
                    "Bahasa antarmuka diubah ke Bahasa Indonesia",
                    "UI language switched to English",
                );
                self.notify_toast(msg);
            }
        }
    }
}

fn vault_contains(vault: Option<&Vault>, target: &Path) -> bool {
    vault.and_then(|v| v.entry_by_path(target)).is_some()
}
