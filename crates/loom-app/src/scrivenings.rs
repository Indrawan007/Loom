use std::path::{Path, PathBuf};

use loom_core::{read_text_file, VaultEntry, VaultIndex};
use relm4::gtk;
use relm4::gtk::prelude::*;
use relm4::ComponentSender;

use crate::app::{App, AppMsg};
use crate::editor::{EditorPrefs, MarkdownEditor, WikiLinkNavAction};
use crate::i18n::humanize_group_name;

pub struct ScriveningsSceneSlot {
    pub path: PathBuf,
    pub editor: MarkdownEditor,
    pub word_label: gtk::Label,
    pub title_label: gtk::Label,
}

/// Multi-widget Continuous Mode (*Scrivenings*) chapter view.
///
/// Renders each scene in a chapter as an isolated borderless `GtkSourceView 5` instance
/// separated by classic literary dividers, keeping per-file Undo/Redo and atomic saves safe.
pub struct ScriveningsChapterView {
    pub container: gtk::Box,
    pub chapter_name: String,
    pub slots: Vec<ScriveningsSceneSlot>,
}

impl std::fmt::Debug for ScriveningsChapterView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScriveningsChapterView")
            .field("chapter_name", &self.chapter_name)
            .field("scene_count", &self.slots.len())
            .finish()
    }
}

impl ScriveningsChapterView {
    pub fn new() -> Self {
        let container = gtk::Box::new(gtk::Orientation::Vertical, 0);
        container.set_hexpand(true);
        container.add_css_class("center-canvas");
        Self {
            container,
            chapter_name: String::new(),
            slots: Vec::new(),
        }
    }

    pub fn clear(&mut self) {
        while let Some(child) = self.container.first_child() {
            self.container.remove(&child);
        }
        self.slots.clear();
        self.chapter_name.clear();
    }

    pub fn load_chapter(
        &mut self,
        chapter_name: &str,
        scenes: &[&VaultEntry],
        prefs: EditorPrefs,
        vault_index: Option<VaultIndex>,
        sender: &ComponentSender<App>,
    ) {
        self.clear();
        self.chapter_name = chapter_name.to_string();
        let chapter_display = humanize_group_name(chapter_name);

        let banner = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        banner.add_css_class("scrivenings-banner");
        banner.set_margin_start(52);
        banner.set_margin_end(52);

        let title_col = gtk::Box::new(gtk::Orientation::Vertical, 2);
        title_col.set_hexpand(true);

        let heading = gtk::Label::new(Some(&chapter_display));
        heading.set_halign(gtk::Align::Start);
        heading.add_css_class("scrivenings-chapter-title");
        title_col.append(&heading);

        let total_words: usize = scenes.iter().map(|s| s.stats.words).sum();
        let meta_lbl = gtk::Label::new(Some(&format!(
            "Mode Scrivenings  ·  {} adegan  ·  {} kata",
            scenes.len(),
            total_words
        )));
        meta_lbl.set_halign(gtk::Align::Start);
        meta_lbl.add_css_class("word-pill");
        title_col.append(&meta_lbl);

        banner.append(&title_col);

        if let Some(first_scene) = scenes.first() {
            let exit_btn = gtk::Button::with_label("Adegan Tunggal");
            exit_btn.add_css_class("flat");
            exit_btn.set_valign(gtk::Align::Center);
            let tx = sender.input_sender().clone();
            let first_path = first_scene.path.clone();
            exit_btn.connect_clicked(move |_| {
                let _ = tx.send(AppMsg::OpenDocument(first_path.clone()));
            });
            banner.append(&exit_btn);
        }

        self.container.append(&banner);

        for (idx, entry) in scenes.iter().enumerate() {
            let divider_box = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            divider_box.add_css_class("scrivenings-divider");
            divider_box.set_margin_top(if idx == 0 { 6 } else { 18 });
            divider_box.set_margin_start(52);
            divider_box.set_margin_end(52);

            let title_label = gtk::Label::new(Some(&format!(
                "✦   {:02}  ·  {}",
                idx + 1,
                entry.display_title
            )));
            title_label.set_hexpand(true);
            title_label.set_halign(gtk::Align::Start);
            title_label.add_css_class("scrivenings-scene-title");

            let word_label = gtk::Label::new(Some(&format!("{} kata", entry.stats.words)));
            word_label.add_css_class("word-pill");

            let open_single_btn = gtk::Button::from_icon_name("go-next-symbolic");
            open_single_btn.add_css_class("flat");
            open_single_btn.add_css_class("compact-icon-btn");
            open_single_btn.set_tooltip_text(Some("Fokuskan adegan ini saja"));
            {
                let tx = sender.input_sender().clone();
                let p = entry.path.clone();
                open_single_btn.connect_clicked(move |_| {
                    let _ = tx.send(AppMsg::OpenDocument(p.clone()));
                });
            }

            divider_box.append(&title_label);
            divider_box.append(&word_label);
            divider_box.append(&open_single_btn);
            self.container.append(&divider_box);

            let scene_path = entry.path.clone();
            let tx_edit = sender.input_sender().clone();
            let tx_nav = sender.input_sender().clone();
            let edit_path = scene_path.clone();

            let editor = MarkdownEditor::new_for_scrivenings(
                move |new_text| {
                    let _ = tx_edit.send(AppMsg::ScriveningsSceneEdited {
                        path: edit_path.clone(),
                        content: new_text,
                    });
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
            );
            editor.set_vault_index(vault_index.clone());
            editor.apply_prefs(prefs);

            if let Ok(raw) = read_text_file(&scene_path) {
                editor.load_text(&raw);
            }

            let focus_ctrl = gtk::EventControllerFocus::new();
            {
                let tx_focus = sender.input_sender().clone();
                let focus_path = scene_path.clone();
                focus_ctrl.connect_enter(move |_| {
                    let _ = tx_focus.send(AppMsg::ScriveningsFocusScene(focus_path.clone()));
                });
            }
            editor.view.add_controller(focus_ctrl);

            self.container.append(&editor.view);

            self.slots.push(ScriveningsSceneSlot {
                path: scene_path,
                editor,
                word_label,
                title_label,
            });
        }
    }

    pub fn apply_prefs(&self, prefs: EditorPrefs) {
        for slot in &self.slots {
            slot.editor.apply_prefs(prefs);
        }
    }

    pub fn set_vault_index(&self, index: Option<VaultIndex>) {
        for slot in &self.slots {
            slot.editor.set_vault_index(index.clone());
        }
    }

    pub fn slot_by_path(&self, path: &Path) -> Option<&ScriveningsSceneSlot> {
        self.slots.iter().find(|s| s.path == path)
    }

    pub fn update_slot_badge(&self, path: &Path, idx_display: Option<&str>, words: usize) {
        if let Some(slot) = self.slot_by_path(path) {
            slot.word_label.set_label(&format!("{words} kata"));
            if let Some(new_title) = idx_display {
                slot.title_label.set_label(new_title);
            }
        }
    }
}
