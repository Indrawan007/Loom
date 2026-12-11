//! Builder dialog & popover untuk aplikasi Loom.
//!
//! Modul ini diekstrak dari `app.rs` sebagai langkah kedua pemecahan
//! berkas tersebut (lihat `docs/AUDIT_BATCH2.md` §3 dan
//! `docs/IMPROVEMENT_PLAN.md` item 2.1). Isinya fungsi bebas pembangun
//! dialog konfirmasi dan popover (lore, snapshot, target) — tanpa ubah
//! perilaku.

use relm4::adw;
use relm4::adw::prelude::*;
use relm4::gtk;
use relm4::gtk::glib;
use relm4::ComponentSender;

use crate::app::{App, AppMsg};

pub(crate) fn popdown_parent_popover(widget: &impl IsA<gtk::Widget>) {
    if let Some(pop) = widget
        .ancestor(gtk::Popover::static_type())
        .and_then(|w| w.downcast::<gtk::Popover>().ok())
    {
        pop.popdown();
    }
}

pub(crate) fn confirm_trash(window: &adw::ApplicationWindow, title: &str, description: &str, action_label: &str, message: AppMsg, sender: &ComponentSender<App>) {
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

pub(crate) fn build_lore_popover<F>(on_submit: F) -> gtk::Popover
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

pub(crate) fn build_snapshot_popover(sender: &ComponentSender<App>) -> gtk::Popover {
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

pub(crate) fn build_targets_popover(sender: &ComponentSender<App>) -> gtk::Popover {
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
