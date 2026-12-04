use std::cell::{Cell, RefCell};
use std::rc::Rc;

use loom_core::VaultSection;
use relm4::gtk;
use relm4::gtk::prelude::*;
use relm4::ComponentSender;

use crate::app::{App, AppMsg};

/// Renders custom YAML Frontmatter metadata (e.g. `peran`, `usia`, `lokasi`, `waktu`)
/// as a whisper-quiet, collapsible inline metadata strip above the literary canvas.
///
/// Collapsed by default on Manuscript scenes so prose opens onto an clean sheet of paper,
/// and expanded automatically on Worldbuilding reference sheets when properties exist.
pub struct FrontmatterPropertiesBar {
    pub container: gtk::Box,
    inner_card: gtk::Box,
    rows_box: gtk::Box,
    toggle_btn: gtk::Button,
    expanded: Rc<Cell<bool>>,
    user_overrode_section: Option<VaultSection>,
    summary_cache: Rc<RefCell<(usize, String)>>,
    last_signature: String,
}

impl std::fmt::Debug for FrontmatterPropertiesBar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FrontmatterPropertiesBar").finish_non_exhaustive()
    }
}

impl FrontmatterPropertiesBar {
    pub fn new(sender: &ComponentSender<App>) -> Self {
        let container = gtk::Box::new(gtk::Orientation::Vertical, 0);
        container.add_css_class("frontmatter-props-bar");
        container.set_margin_top(6);
        container.set_margin_start(52);
        container.set_margin_end(52);

        let inner_card = gtk::Box::new(gtk::Orientation::Vertical, 6);

        let header = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let toggle_btn = gtk::Button::with_label("▸ Properties");
        toggle_btn.add_css_class("flat");
        toggle_btn.add_css_class("frontmatter-summary-btn");
        toggle_btn.set_halign(gtk::Align::Start);

        let spacer = gtk::Label::new(None);
        spacer.set_hexpand(true);

        let add_popover = build_add_property_popover(sender);
        let add_btn = gtk::MenuButton::builder()
            .icon_name("list-add-symbolic")
            .popover(&add_popover)
            .build();
        add_btn.add_css_class("flat");
        add_btn.add_css_class("compact-icon-btn");
        add_btn.set_valign(gtk::Align::Center);
        add_btn.set_tooltip_text(Some(
            "Add a YAML frontmatter property (e.g. role, age, location)",
        ));

        header.append(&toggle_btn);
        header.append(&spacer);
        header.append(&add_btn);

        let rows_box = gtk::Box::new(gtk::Orientation::Vertical, 2);
        rows_box.set_visible(false);

        let expanded = Rc::new(Cell::new(false));
        let summary_cache: Rc<RefCell<(usize, String)>> =
            Rc::new(RefCell::new((0, String::new())));

        {
            let expanded_cl = expanded.clone();
            let rows_cl = rows_box.clone();
            let card_cl = inner_card.clone();
            let summary_cl = summary_cache.clone();
            toggle_btn.connect_clicked(move |btn| {
                let (count, ref preview) = *summary_cl.borrow();
                if count == 0 {
                    return;
                }
                let next = !expanded_cl.get();
                expanded_cl.set(next);
                rows_cl.set_visible(next);
                if next {
                    card_cl.add_css_class("frontmatter-props-expanded");
                } else {
                    card_cl.remove_css_class("frontmatter-props-expanded");
                }
                btn.set_label(&format_toggle_label(next, count, preview));
            });
        }

        inner_card.append(&header);
        inner_card.append(&rows_box);
        container.append(&inner_card);

        Self {
            container,
            inner_card,
            rows_box,
            toggle_btn,
            expanded,
            user_overrode_section: None,
            summary_cache,
            last_signature: String::new(),
        }
    }

    pub fn set_horizontal_margin(&self, margin_px: i32) {
        self.container.set_margin_start(margin_px);
        self.container.set_margin_end(margin_px);
    }

    pub fn sync_properties(
        &mut self,
        pairs: &[(String, String)],
        section: Option<VaultSection>,
        sender: &ComponentSender<App>,
    ) {
        // Default to calm collapsed mode for Manuscript prose; expand for Worldbuilding sheets!
        if self.user_overrode_section != section {
            self.user_overrode_section = section;
            let default_open = section == Some(VaultSection::Worldbuilding) && !pairs.is_empty();
            self.expanded.set(default_open);
        }

        let preview = pairs
            .iter()
            .take(3)
            .map(|(_, v)| v.as_str())
            .filter(|v| !v.is_empty())
            .collect::<Vec<_>>()
            .join("  ·  ");

        *self.summary_cache.borrow_mut() = (pairs.len(), preview.clone());

        let is_open = self.expanded.get() && !pairs.is_empty();
        self.rows_box.set_visible(is_open);
        self.toggle_btn.set_visible(!pairs.is_empty());
        if is_open {
            self.inner_card.add_css_class("frontmatter-props-expanded");
        } else {
            self.inner_card
                .remove_css_class("frontmatter-props-expanded");
        }
        self.toggle_btn
            .set_label(&format_toggle_label(is_open, pairs.len(), &preview));

        let sig = pairs
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("\x1f");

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
            key_lbl.set_width_chars(14);
            key_lbl.set_xalign(0.0);
            key_lbl.set_ellipsize(gtk::pango::EllipsizeMode::End);
            key_lbl.add_css_class("frontmatter-prop-key");

            let val_entry = gtk::Entry::new();
            val_entry.set_text(value);
            val_entry.set_hexpand(true);
            val_entry.set_has_frame(false);
            val_entry.add_css_class("frontmatter-prop-entry");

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
            del_btn.add_css_class("compact-icon-btn");
            del_btn.set_valign(gtk::Align::Center);
            del_btn.set_tooltip_text(Some("Delete this property"));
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

fn format_toggle_label(expanded: bool, count: usize, preview: &str) -> String {
    if count == 0 {
        return String::new();
    }
    if expanded {
        format!("▾ {count} properties")
    } else if preview.is_empty() {
        format!("▸ {count} properties")
    } else {
        let short: String = preview.chars().take(68).collect();
        let suffix = if preview.chars().count() > 68 { "…" } else { "" };
        format!("▸ {count} properties  ·  {short}{suffix}")
    }
}

fn build_add_property_popover(sender: &ComponentSender<App>) -> gtk::Popover {
    let popover = gtk::Popover::new();
    let vbox = gtk::Box::new(gtk::Orientation::Vertical, 8);
    vbox.set_margin_top(10);
    vbox.set_margin_bottom(10);
    vbox.set_margin_start(10);
    vbox.set_margin_end(10);
    vbox.set_width_request(240);

    let key_entry = gtk::Entry::new();
    key_entry.set_placeholder_text(Some("Property (e.g. role / location)"));

    let val_entry = gtk::Entry::new();
    val_entry.set_placeholder_text(Some("Value (e.g. North Harbor)"));

    let add_btn = gtk::Button::with_label("Add Property");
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
