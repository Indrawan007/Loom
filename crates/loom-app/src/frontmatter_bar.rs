use std::cell::Cell;
use std::rc::Rc;

use relm4::gtk;
use relm4::gtk::prelude::*;
use relm4::ComponentSender;

use crate::app::{App, AppMsg};

/// Renders custom YAML Frontmatter metadata (e.g. `peran`, `usia`, `wilayah`)
/// as a clean, collapsible interactive properties table at the top of the editor.
pub struct FrontmatterPropertiesBar {
    pub container: gtk::Box,
    rows_box: gtk::Box,
    toggle_btn: gtk::Button,
    expanded: Rc<Cell<bool>>,
    last_signature: String,
}

impl std::fmt::Debug for FrontmatterPropertiesBar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FrontmatterPropertiesBar").finish_non_exhaustive()
    }
}

impl FrontmatterPropertiesBar {
    pub fn new(sender: &ComponentSender<App>) -> Self {
        let container = gtk::Box::new(gtk::Orientation::Vertical, 6);
        container.add_css_class("frontmatter-props-bar");
        container.set_margin_top(12);
        container.set_margin_bottom(4);
        container.set_margin_start(38);
        container.set_margin_end(38);

        let header = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let toggle_btn = gtk::Button::with_label("▾ Properti Dokumen (0)");
        toggle_btn.add_css_class("flat");
        toggle_btn.set_halign(gtk::Align::Start);

        let spacer = gtk::Label::new(None);
        spacer.set_hexpand(true);

        let add_popover = build_add_property_popover(sender);
        let add_btn = gtk::MenuButton::builder()
            .label("+ Properti")
            .popover(&add_popover)
            .build();
        add_btn.add_css_class("flat");
        add_btn.set_tooltip_text(Some("Tambah atribut YAML Frontmatter baru (mis. usia, peran, lokasi)"));

        header.append(&toggle_btn);
        header.append(&spacer);
        header.append(&add_btn);

        let rows_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
        let expanded = Rc::new(Cell::new(true));

        {
            let expanded_cl = expanded.clone();
            let rows_cl = rows_box.clone();
            toggle_btn.connect_clicked(move |btn| {
                let next = !expanded_cl.get();
                expanded_cl.set(next);
                rows_cl.set_visible(next);
                let current_lbl = btn.label().unwrap_or_default();
                let stripped = current_lbl
                    .trim_start_matches('▾')
                    .trim_start_matches('▸')
                    .trim();
                let arrow = if next { "▾" } else { "▸" };
                btn.set_label(&format!("{arrow} {stripped}"));
            });
        }

        container.append(&header);
        container.append(&rows_box);

        Self {
            container,
            rows_box,
            toggle_btn,
            expanded,
            last_signature: String::new(),
        }
    }

    pub fn sync_properties(&mut self, pairs: &[(String, String)], sender: &ComponentSender<App>) {
        let sig = pairs
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("\x1f");

        let arrow = if self.expanded.get() { "▾" } else { "▸" };
        self.toggle_btn
            .set_label(&format!("{arrow} Properti Dokumen ({})", pairs.len()));
        self.rows_box.set_visible(self.expanded.get() && !pairs.is_empty());

        if sig == self.last_signature {
            return;
        }
        self.last_signature = sig;

        while let Some(child) = self.rows_box.first_child() {
            self.rows_box.remove(&child);
        }

        for (key, value) in pairs {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            row.add_css_class("frontmatter-prop-row");

            let key_lbl = gtk::Label::new(Some(key));
            key_lbl.set_width_chars(16);
            key_lbl.set_xalign(0.0);
            key_lbl.set_ellipsize(gtk::pango::EllipsizeMode::End);
            key_lbl.add_css_class("frontmatter-prop-key");

            let val_entry = gtk::Entry::new();
            val_entry.set_text(value);
            val_entry.set_hexpand(true);

            {
                let tx = sender.input_sender().clone();
                let k = key.clone();
                val_entry.connect_activate(move |entry| {
                    let _ = tx.send(AppMsg::UpsertExtraProperty {
                        key: k.clone(),
                        value: entry.text().to_string(),
                    });
                });
            }

            {
                let focus_ctrl = gtk::EventControllerFocus::new();
                let tx = sender.input_sender().clone();
                let k = key.clone();
                let orig_val = value.clone();
                let entry_weak = val_entry.downgrade();
                focus_ctrl.connect_leave(move |_| {
                    if let Some(entry) = entry_weak.upgrade() {
                        let new_val = entry.text().to_string();
                        if new_val != orig_val {
                            let _ = tx.send(AppMsg::UpsertExtraProperty {
                                key: k.clone(),
                                value: new_val,
                            });
                        }
                    }
                });
                val_entry.add_controller(focus_ctrl);
            }

            let del_btn = gtk::Button::from_icon_name("window-close-symbolic");
            del_btn.add_css_class("flat");
            del_btn.set_tooltip_text(Some("Hapus properti ini"));
            {
                let tx = sender.input_sender().clone();
                let k = key.clone();
                del_btn.connect_clicked(move |_| {
                    let _ = tx.send(AppMsg::RemoveExtraProperty(k.clone()));
                });
            }

            row.append(&key_lbl);
            row.append(&val_entry);
            row.append(&del_btn);
            self.rows_box.append(&row);
        }
    }
}

fn build_add_property_popover(sender: &ComponentSender<App>) -> gtk::Popover {
    let popover = gtk::Popover::new();
    let vbox = gtk::Box::new(gtk::Orientation::Vertical, 8);
    vbox.set_margin_top(10);
    vbox.set_margin_bottom(10);
    vbox.set_margin_start(10);
    vbox.set_margin_end(10);
    vbox.set_width_request(230);

    let key_entry = gtk::Entry::new();
    key_entry.set_placeholder_text(Some("Nama properti (mis. peran / usia)"));

    let val_entry = gtk::Entry::new();
    val_entry.set_placeholder_text(Some("Nilai properti (mis. Antagonis)"));

    let add_btn = gtk::Button::with_label("Simpan Properti");
    add_btn.add_css_class("suggested-action");

    {
        let tx = sender.input_sender().clone();
        let pop_weak = popover.downgrade();
        let key_cl = key_entry.clone();
        let val_cl = val_entry.clone();
        add_btn.connect_clicked(move |_| {
            let k = key_cl.text().trim().to_string();
            let v = val_cl.text().trim().to_string();
            if !k.is_empty() {
                let _ = tx.send(AppMsg::UpsertExtraProperty { key: k, value: v });
                key_cl.set_text("");
                val_cl.set_text("");
                if let Some(p) = pop_weak.upgrade() {
                    p.popdown();
                }
            }
        });
    }

    {
        let add_btn_cl = add_btn.clone();
        val_entry.connect_activate(move |_| {
            add_btn_cl.emit_clicked();
        });
    }

    vbox.append(&key_entry);
    vbox.append(&val_entry);
    vbox.append(&add_btn);
    popover.set_child(Some(&vbox));
    popover
}
