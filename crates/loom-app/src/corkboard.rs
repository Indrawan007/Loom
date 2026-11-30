use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use loom_core::{SceneStatus, Vault};
use relm4::gtk;
use relm4::gtk::gdk;
use relm4::gtk::glib;
use relm4::gtk::pango;
use relm4::gtk::prelude::*;
use relm4::ComponentSender;

use crate::app::{App, AppMsg};
use crate::i18n::{format_count, humanize_group_name, UiLocale};

const CORKBOARD_DND_PREFIX: &str = "LOOM_CORKBOARD:";

/// Interactive index-card Corkboard View (`GtkFlowBox` with visual Drag-and-Drop reordering).
pub struct CorkboardView {
    pub container: gtk::Box,
    filter_dropdown: gtk::DropDown,
    filter_sig: glib::SignalHandlerId,
    summary_label: gtk::Label,
    scrivenings_btn: gtk::Button,
    flow_box: gtk::FlowBox,
    chapters_cache: Rc<RefCell<Vec<String>>>,
}

impl std::fmt::Debug for CorkboardView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CorkboardView").finish_non_exhaustive()
    }
}

impl CorkboardView {
    pub fn new(sender: &ComponentSender<App>) -> Self {
        let container = gtk::Box::new(gtk::Orientation::Vertical, 8);
        container.set_hexpand(true);
        container.set_vexpand(true);
        container.add_css_class("center-canvas");

        // Minimal top filter bar
        let toolbar = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        toolbar.add_css_class("corkboard-toolbar");

        let chapters_cache: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let filter_dropdown = gtk::DropDown::from_strings(&["Seluruh Naskah"]);
        filter_dropdown.set_tooltip_text(Some("Saring kartu adegan berdasarkan Bab"));

        let filter_sig = {
            let tx = sender.input_sender().clone();
            let cache_cl = chapters_cache.clone();
            filter_dropdown.connect_selected_notify(move |dd| {
                let idx = dd.selected() as usize;
                let chosen = if idx == 0 {
                    None
                } else {
                    cache_cl.borrow().get(idx - 1).cloned()
                };
                let _ = tx.send(AppMsg::SetCorkboardFilter(chosen));
            })
        };
        toolbar.append(&filter_dropdown);

        let summary_label = gtk::Label::new(Some("0 adegan"));
        summary_label.add_css_class("word-pill");
        summary_label.set_hexpand(true);
        summary_label.set_halign(gtk::Align::Start);
        toolbar.append(&summary_label);

        let scrivenings_btn = gtk::Button::with_label("Buka Scrivenings");
        scrivenings_btn.add_css_class("flat");
        scrivenings_btn.set_visible(false);
        {
            let tx = sender.input_sender().clone();
            let cache_cl = chapters_cache.clone();
            let dd_cl = filter_dropdown.clone();
            scrivenings_btn.connect_clicked(move |_| {
                let idx = dd_cl.selected() as usize;
                if idx > 0 {
                    if let Some(ch) = cache_cl.borrow().get(idx - 1).cloned() {
                        let _ = tx.send(AppMsg::OpenChapterScrivenings(ch));
                    }
                }
            });
        }
        toolbar.append(&scrivenings_btn);

        let exit_btn = gtk::Button::with_label("Kembali ke Editor");
        exit_btn.add_css_class("flat");
        {
            let tx = sender.input_sender().clone();
            exit_btn.connect_clicked(move |_| {
                let _ = tx.send(AppMsg::ToggleCorkboard);
            });
        }
        toolbar.append(&exit_btn);

        container.append(&toolbar);

        // Scrollable tactile index-card board
        let scroller = gtk::ScrolledWindow::new();
        scroller.set_vexpand(true);
        scroller.set_hexpand(true);
        scroller.set_hscrollbar_policy(gtk::PolicyType::Never);

        let flow_box = gtk::FlowBox::new();
        flow_box.set_selection_mode(gtk::SelectionMode::None);
        flow_box.set_homogeneous(true);
        flow_box.set_min_children_per_line(1);
        flow_box.set_max_children_per_line(4);
        flow_box.set_column_spacing(18);
        flow_box.set_row_spacing(18);
        flow_box.set_valign(gtk::Align::Start);
        flow_box.set_margin_top(14);
        flow_box.set_margin_bottom(36);
        flow_box.set_margin_start(28);
        flow_box.set_margin_end(28);

        scroller.set_child(Some(&flow_box));
        container.append(&scroller);

        Self {
            container,
            filter_dropdown,
            filter_sig,
            summary_label,
            scrivenings_btn,
            flow_box,
            chapters_cache,
        }
    }

    /// Rebuilds the Corkboard index cards from `vault` using `chapter_filter`.
    pub fn refresh(
        &self,
        vault: Option<&Vault>,
        chapter_filter: Option<&str>,
        active_file: Option<&PathBuf>,
        locale: UiLocale,
        sender: &ComponentSender<App>,
    ) {
        while let Some(child) = self.flow_box.first_child() {
            self.flow_box.remove(&child);
        }

        let Some(vault) = vault else {
            return;
        };

        let chapters = vault.manuscript_chapters();
        {
            *self.chapters_cache.borrow_mut() = chapters.clone();
        }

        let all_label = locale
            .tr("Seluruh Naskah", "Full Manuscript")
            .to_string();
        let mut display_labels: Vec<String> = Vec::with_capacity(chapters.len() + 1);
        display_labels.push(all_label);
        for ch in &chapters {
            display_labels.push(vault.config.binder.chapter_titles.get(ch).cloned().unwrap_or_else(|| humanize_group_name(ch)));
        }
        let label_refs: Vec<&str> = display_labels.iter().map(String::as_str).collect();

        let selected_idx = chapter_filter
            .and_then(|f| chapters.iter().position(|c| c == f).map(|i| (i + 1) as u32))
            .unwrap_or(0);

        self.filter_dropdown.block_signal(&self.filter_sig);
        self.filter_dropdown
            .set_model(Some(&gtk::StringList::new(&label_refs)));
        self.filter_dropdown.set_selected(selected_idx);
        self.filter_dropdown.unblock_signal(&self.filter_sig);

        self.scrivenings_btn.set_visible(selected_idx > 0);

        let scenes = vault.manuscript_scenes(chapter_filter);
        let total_words: usize = scenes.iter().map(|s| s.stats.words).sum();
        let summary_text = match locale {
            UiLocale::Id => format!(
                "{} adegan  ·  {} kata  ·  seret kartu untuk mengurutkan alur",
                scenes.len(),
                format_count(total_words, locale)
            ),
            UiLocale::En => format!(
                "{} scenes  ·  {} words  ·  drag cards to reorder plot",
                scenes.len(),
                format_count(total_words, locale)
            ),
        };
        self.summary_label.set_label(&summary_text);

        for (idx, entry) in scenes.iter().enumerate() {
            let is_current = active_file == Some(&entry.path);
            let chapter_title = vault.config.binder.chapter_titles.get(&entry.group)
                .cloned().unwrap_or_else(|| humanize_group_name(&entry.group));
            let card = build_index_card(idx + 1, entry, &chapter_title, is_current, locale, sender);
            self.flow_box.append(&card);
        }
    }
}

fn build_index_card(
    index_1based: usize,
    entry: &loom_core::VaultEntry,
    chapter_title: &str,
    is_current: bool,
    locale: UiLocale,
    sender: &ComponentSender<App>,
) -> gtk::Box {
    let card = gtk::Box::new(gtk::Orientation::Vertical, 8);
    card.add_css_class("corkboard-card");
    if is_current {
        card.add_css_class("corkboard-card-active");
    }
    if let Some(status) = entry.status {
        card.add_css_class(match status {
            SceneStatus::ToDo => "corkboard-status-todo",
            SceneStatus::FirstDraft => "corkboard-status-draft",
            SceneStatus::Revised => "corkboard-status-revised",
            SceneStatus::Final => "corkboard-status-final",
        });
    }
    card.set_width_request(255);
    card.set_valign(gtk::Align::Fill);

    // Top row: subtle index number + humanized chapter name + editorial status dot
    let top_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);

    let drag_lbl = gtk::Label::new(Some(&format!("{index_1based:02}")));
    drag_lbl.add_css_class("word-pill");
    drag_lbl.set_tooltip_text(Some(locale.tr(
        "Seret kartu ini untuk mengubah urutan adegan",
        "Drag this card to reorder scenes",
    )));
    top_row.append(&drag_lbl);

    let chap_lbl = gtk::Label::new(Some(chapter_title));
    chap_lbl.set_ellipsize(pango::EllipsizeMode::End);
    chap_lbl.set_hexpand(true);
    chap_lbl.set_halign(gtk::Align::Start);
    chap_lbl.add_css_class("word-pill");
    top_row.append(&chap_lbl);

    if let Some(st) = entry.status {
        let st_lbl = gtk::Label::new(Some(&format!("● {}", st.label())));
        st_lbl.add_css_class("status-dot");
        st_lbl.add_css_class(st.css_class());
        top_row.append(&st_lbl);
    }

    card.append(&top_row);

    // Title row: clickable title + compact Split View icon
    let title_row = gtk::Box::new(gtk::Orientation::Horizontal, 4);

    let open_btn = gtk::Button::new();
    open_btn.add_css_class("flat");
    open_btn.set_hexpand(true);
    open_btn.set_tooltip_text(Some(locale.tr(
        "Buka adegan di editor",
        "Open scene in editor",
    )));
    let title_lbl = gtk::Label::new(Some(&entry.display_title));
    title_lbl.set_halign(gtk::Align::Start);
    title_lbl.set_ellipsize(pango::EllipsizeMode::End);
    title_lbl.add_css_class("corkboard-card-title");
    open_btn.set_child(Some(&title_lbl));
    {
        let tx = sender.input_sender().clone();
        let target_path = entry.path.clone();
        open_btn.connect_clicked(move |_| {
            let _ = tx.send(AppMsg::OpenDocument(target_path.clone()));
        });
    }

    let split_btn = gtk::Button::from_icon_name("view-dual-symbolic");
    split_btn.add_css_class("flat");
    split_btn.add_css_class("compact-icon-btn");
    split_btn.set_valign(gtk::Align::Center);
    split_btn.set_tooltip_text(Some(locale.tr(
        "Buka di Split View",
        "Open in Split View",
    )));
    {
        let tx = sender.input_sender().clone();
        let target_path = entry.path.clone();
        split_btn.connect_clicked(move |_| {
            let _ = tx.send(AppMsg::OpenInSplitView(target_path.clone()));
        });
    }

    title_row.append(&open_btn);
    title_row.append(&split_btn);
    card.append(&title_row);

    // Inline editable Synopsis area
    let syn_buf = gtk::TextBuffer::new(None);
    let initial_synopsis = entry.synopsis.clone().unwrap_or_default();
    syn_buf.set_text(&initial_synopsis);

    let syn_view = gtk::TextView::with_buffer(&syn_buf);
    syn_view.set_wrap_mode(gtk::WrapMode::WordChar);
    syn_view.set_accepts_tab(false);
    syn_view.set_vexpand(true);
    syn_view.set_height_request(88);
    syn_view.add_css_class("corkboard-synopsis");
    syn_view.set_tooltip_text(Some(locale.tr(
        "Sunting sinopsis adegan langsung di kartu ini",
        "Edit scene synopsis directly on this card",
    )));

    {
        let focus_ctrl = gtk::EventControllerFocus::new();
        let tx = sender.input_sender().clone();
        let path_cl = entry.path.clone();
        let orig = Rc::new(RefCell::new(initial_synopsis));
        let buf_cl = syn_buf.clone();
        focus_ctrl.connect_leave(move |_| {
            let new_syn = buf_cl
                .text(&buf_cl.start_iter(), &buf_cl.end_iter(), false)
                .trim()
                .to_string();
            if *orig.borrow() != new_syn {
                *orig.borrow_mut() = new_syn.clone();
                let _ = tx.send(AppMsg::UpdateCardSynopsis {
                    path: path_cl.clone(),
                    synopsis: new_syn,
                });
            }
        });
        syn_view.add_controller(focus_ctrl);
    }

    card.append(&syn_view);

    // Clean Footer row: POV + word count (no emoji clutter)
    let footer = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let pov_text = entry
        .pov
        .as_deref()
        .map(|p| format!("POV · {p}"))
        .unwrap_or_default();
    let pov_lbl = gtk::Label::new(Some(&pov_text));
    pov_lbl.set_halign(gtk::Align::Start);
    pov_lbl.set_hexpand(true);
    pov_lbl.set_ellipsize(pango::EllipsizeMode::End);
    pov_lbl.add_css_class("word-pill");

    let wc_lbl = gtk::Label::new(Some(&match locale {
        UiLocale::Id => format!("{} kata", format_count(entry.stats.words, locale)),
        UiLocale::En => format!("{} words", format_count(entry.stats.words, locale)),
    }));
    wc_lbl.add_css_class("word-pill");

    footer.append(&pov_lbl);
    footer.append(&wc_lbl);
    card.append(&footer);

    // Drag-and-Drop Source & DropTarget for visual plot reordering
    let drag_source = gtk::DragSource::new();
    drag_source.set_actions(gdk::DragAction::MOVE);
    {
        let p_str = format!("{CORKBOARD_DND_PREFIX}{}", entry.path.to_string_lossy());
        drag_source.connect_prepare(move |_, _, _| {
            Some(gdk::ContentProvider::for_value(&p_str.to_value()))
        });
    }
    card.add_controller(drag_source);

    let drop_target = gtk::DropTarget::new(glib::Type::STRING, gdk::DragAction::MOVE);
    {
        let card_enter = card.clone();
        drop_target.connect_enter(move |_, _, _| {
            card_enter.add_css_class("corkboard-drop-active");
            gdk::DragAction::MOVE
        });
    }
    {
        let card_leave = card.clone();
        drop_target.connect_leave(move |_| {
            card_leave.remove_css_class("corkboard-drop-active");
        });
    }
    {
        let card_drop = card.clone();
        let target_path = entry.path.clone();
        let tx = sender.input_sender().clone();
        drop_target.connect_drop(move |_, val, _, _| {
            card_drop.remove_css_class("corkboard-drop-active");
            if let Ok(raw_str) = val.get::<String>() {
                if let Some(stripped) = raw_str.strip_prefix(CORKBOARD_DND_PREFIX) {
                    let dragged_path = PathBuf::from(stripped);
                    if dragged_path != target_path {
                        let _ = tx.send(AppMsg::ReorderManuscript {
                            dragged: dragged_path,
                            target: target_path.clone(),
                        });
                        return true;
                    }
                }
            }
            false
        });
    }
    card.add_controller(drop_target);

    card
}
