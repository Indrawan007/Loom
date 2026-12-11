//! Widget panel Inspector (canvas sebelah kanan).
//!
//! Diekstrak dari `app.rs` sebagai langkah ketiga pemecahan berkas itu
//! (lihat `docs/AUDIT_BATCH2.md` §3). Hanya berisi builder widget + sinkron
//! buffer; tanpa ubah perilaku.

use relm4::adw::prelude::*;
use relm4::gtk;
use relm4::gtk::glib;
use relm4::ComponentSender;

use crate::app::{App, AppMsg};
use crate::state::non_empty_trimmed;
use loom_core::SceneStatus;

pub(crate) fn buffer_text(buf: &gtk::TextBuffer) -> String {
    let start = buf.start_iter();
    let end = buf.end_iter();
    buf.text(&start, &end, false).to_string()
}

/// Dibaca langsung oleh `view!` di `app.rs` (lewat `let` sebelum `view!`),
/// sehingga field widget yang dipakai macro harus `pub(crate)`.
pub(crate) struct InspectorControls {
    pub(crate) status_dropdown: gtk::DropDown,
    status_sig: glib::SignalHandlerId,
    pub(crate) pov_entry: gtk::Entry,
    pov_sig: glib::SignalHandlerId,
    pub(crate) synopsis_view: gtk::TextView,
    synopsis_buf: gtk::TextBuffer,
    synopsis_sig: glib::SignalHandlerId,
    pub(crate) notes_view: gtk::TextView,
    notes_buf: gtk::TextBuffer,
    notes_sig: glib::SignalHandlerId,
}

impl InspectorControls {
    pub(crate) fn new(sender: &ComponentSender<App>) -> Self {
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

    pub(crate) fn sync_from_metadata(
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

    pub(crate) fn read_values(&self) -> (Option<SceneStatus>, Option<String>, Option<String>, Option<String>) {
        let status = SceneStatus::from_dropdown_index(self.status_dropdown.selected());
        let pov = non_empty_trimmed(self.pov_entry.text().as_str());
        let synopsis = non_empty_trimmed(&buffer_text(&self.synopsis_buf));
        let notes = non_empty_trimmed(&buffer_text(&self.notes_buf));
        (status, pov, synopsis, notes)
    }
}
