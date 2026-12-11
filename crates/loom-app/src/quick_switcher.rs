//! Popover Quick Switcher (pencarian cepat lintas scene/karakter/tag).
//!
//! Diekstrak dari `app.rs` sebagai langkah ketiga pemecahan berkas itu
//! (lihat `docs/AUDIT_BATCH2.md` §3). Tanpa ubah perilaku.

use relm4::adw::prelude::*;
use relm4::gtk;
use relm4::ComponentSender;
use loom_core::Vault;

use crate::app::{App, AppMsg};
use crate::i18n::humanize_group_name;

/// `popover` & `search_entry` dibaca langsung oleh `app.rs` (buka/tutup
/// switcher), jadi perlu `pub(crate)`; `results_box` hanya dipakai internal.
pub(crate) struct QuickSwitcherWidgets {
    pub(crate) popover: gtk::Popover,
    pub(crate) search_entry: gtk::Entry,
    results_box: gtk::Box,
}

impl QuickSwitcherWidgets {
    pub(crate) fn new(sender: &ComponentSender<App>) -> Self {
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

    pub(crate) fn populate_results(&self, vault: Option<&Vault>, query: &str, sender: &ComponentSender<App>) {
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
