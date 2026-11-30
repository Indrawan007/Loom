use std::path::PathBuf;

use relm4::factory::{DynamicIndex, FactoryComponent, FactorySender};
use relm4::gtk;
use relm4::gtk::prelude::*;

use crate::i18n::humanize_group_name;

#[derive(Debug, Clone)]
pub struct BacklinkRowInit {
    pub source_path: PathBuf,
    pub source_title: String,
    pub source_group: String,
    pub line_number: usize,
    pub context_snippet: String,
}

#[derive(Debug, Clone)]
pub enum BacklinkRowMsg {
    OpenClicked,
    OpenSplitClicked,
}

#[derive(Debug, Clone)]
pub enum BacklinkRowOutput {
    OpenSource(PathBuf),
    OpenSourceInSplit(PathBuf),
}

#[derive(Debug)]
pub struct BacklinkRowItem {
    pub source_path: PathBuf,
    pub source_title: String,
    pub source_group_display: String,
    pub line_number: usize,
    pub context_snippet: String,
}

#[relm4::factory(pub)]
impl FactoryComponent for BacklinkRowItem {
    type Init = BacklinkRowInit;
    type Input = BacklinkRowMsg;
    type Output = BacklinkRowOutput;
    type CommandOutput = ();
    type ParentWidget = gtk::Box;

    view! {
        root = gtk::Box {
            set_orientation: gtk::Orientation::Vertical,
            set_spacing: 4,
            add_css_class: "snapshot-row",

            gtk::Box {
                set_orientation: gtk::Orientation::Horizontal,
                set_spacing: 4,

                gtk::Button {
                    add_css_class: "flat",
                    set_hexpand: true,
                    connect_clicked => BacklinkRowMsg::OpenClicked,

                    gtk::Box {
                        set_orientation: gtk::Orientation::Vertical,
                        set_spacing: 3,

                        gtk::Box {
                            set_orientation: gtk::Orientation::Horizontal,
                            set_spacing: 6,

                            gtk::Label {
                                set_label: &self.source_title,
                                set_hexpand: true,
                                set_halign: gtk::Align::Start,
                                set_ellipsize: gtk::pango::EllipsizeMode::End,
                            },

                            gtk::Label {
                                set_label: &format!("{} · brs {}", self.source_group_display, self.line_number),
                                add_css_class: "word-pill",
                            },
                        },

                        gtk::Label {
                            set_label: &self.context_snippet,
                            set_halign: gtk::Align::Start,
                            set_wrap: true,
                            add_css_class: "backlink-quote",
                        },
                    },
                },

                gtk::Button {
                    set_icon_name: "view-dual-symbolic",
                    add_css_class: "flat",
                    add_css_class: "compact-icon-btn",
                    set_valign: gtk::Align::Center,
                    set_tooltip_text: Some("Buka di Split View"),
                    connect_clicked => BacklinkRowMsg::OpenSplitClicked,
                },
            },
        }
    }

    fn init_model(init: Self::Init, _index: &DynamicIndex, _sender: FactorySender<Self>) -> Self {
        let source_group_display = humanize_group_name(&init.source_group);
        Self {
            source_path: init.source_path,
            source_title: init.source_title,
            source_group_display,
            line_number: init.line_number,
            context_snippet: init.context_snippet,
        }
    }

    fn update(&mut self, msg: Self::Input, sender: FactorySender<Self>) {
        match msg {
            BacklinkRowMsg::OpenClicked => {
                let _ = sender.output(BacklinkRowOutput::OpenSource(self.source_path.clone()));
            }
            BacklinkRowMsg::OpenSplitClicked => {
                let _ = sender.output(BacklinkRowOutput::OpenSourceInSplit(
                    self.source_path.clone(),
                ));
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct SnapshotRowInit {
    pub id: String,
    pub label: String,
    pub created_at: String,
    pub words: usize,
    pub delta_text: String,
}

#[derive(Debug, Clone)]
pub enum SnapshotRowMsg {
    RestoreClicked,
}

#[derive(Debug, Clone)]
pub enum SnapshotRowOutput {
    RestoreSnapshot(String),
}

#[derive(Debug)]
pub struct SnapshotRowItem {
    pub id: String,
    pub label: String,
    pub created_at: String,
    pub words: usize,
    pub delta_text: String,
}

#[relm4::factory(pub)]
impl FactoryComponent for SnapshotRowItem {
    type Init = SnapshotRowInit;
    type Input = SnapshotRowMsg;
    type Output = SnapshotRowOutput;
    type CommandOutput = ();
    type ParentWidget = gtk::Box;

    view! {
        root = gtk::Box {
            set_orientation: gtk::Orientation::Horizontal,
            set_spacing: 6,
            add_css_class: "snapshot-row",

            gtk::Box {
                set_orientation: gtk::Orientation::Vertical,
                set_spacing: 2,
                set_hexpand: true,

                gtk::Label {
                    set_label: &self.label,
                    set_halign: gtk::Align::Start,
                    set_ellipsize: gtk::pango::EllipsizeMode::End,
                },

                gtk::Label {
                    set_label: &format!("{}  ·  {} kata ({})", self.created_at, self.words, self.delta_text),
                    set_halign: gtk::Align::Start,
                    set_ellipsize: gtk::pango::EllipsizeMode::End,
                    add_css_class: "inspector-stat-label",
                },
            },

            gtk::Button {
                set_icon_name: "document-revert-symbolic",
                add_css_class: "flat",
                add_css_class: "compact-icon-btn",
                set_valign: gtk::Align::Center,
                set_tooltip_text: Some("Pulihkan versi ini (otomatis menyimpan cadangan versi saat ini)"),
                connect_clicked => SnapshotRowMsg::RestoreClicked,
            },
        }
    }

    fn init_model(init: Self::Init, _index: &DynamicIndex, _sender: FactorySender<Self>) -> Self {
        Self {
            id: init.id,
            label: init.label,
            created_at: init.created_at,
            words: init.words,
            delta_text: init.delta_text,
        }
    }

    fn update(&mut self, msg: Self::Input, sender: FactorySender<Self>) {
        match msg {
            SnapshotRowMsg::RestoreClicked => {
                let _ = sender.output(SnapshotRowOutput::RestoreSnapshot(self.id.clone()));
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct TrashRowInit {
    pub id: String,
    pub title: String,
    pub original_rel_path: String,
}

#[derive(Debug, Clone)]
pub enum TrashRowMsg {
    RestoreClicked,
    DeleteClicked,
}

#[derive(Debug, Clone)]
pub enum TrashRowOutput {
    RestoreFromTrash(String),
    DeleteFromTrash(String),
}

#[derive(Debug)]
pub struct TrashRowItem {
    pub id: String,
    pub title: String,
    pub original_rel_path: String,
}

#[relm4::factory(pub)]
impl FactoryComponent for TrashRowItem {
    type Init = TrashRowInit;
    type Input = TrashRowMsg;
    type Output = TrashRowOutput;
    type CommandOutput = ();
    type ParentWidget = gtk::Box;

    view! {
        root = gtk::Box {
            set_orientation: gtk::Orientation::Horizontal,
            set_spacing: 8,
            add_css_class: "snapshot-row",

            gtk::Box {
                set_orientation: gtk::Orientation::Vertical,
                set_spacing: 2,
                set_hexpand: true,

                gtk::Label {
                    set_label: &self.title,
                    set_halign: gtk::Align::Start,
                    set_ellipsize: gtk::pango::EllipsizeMode::End,
                },

                gtk::Label {
                    set_label: &self.original_rel_path,
                    set_halign: gtk::Align::Start,
                    set_ellipsize: gtk::pango::EllipsizeMode::End,
                    add_css_class: "inspector-stat-label",
                },
            },

            gtk::Button {
                set_label: "Pulihkan",
                add_css_class: "flat",
                set_valign: gtk::Align::Center,
                connect_clicked => TrashRowMsg::RestoreClicked,
            },

            gtk::Button {
                set_icon_name: "user-trash-symbolic",
                add_css_class: "flat",
                set_valign: gtk::Align::Center,
                set_tooltip_text: Some("Hapus selamanya"),
                connect_clicked => TrashRowMsg::DeleteClicked,
            },
        }
    }

    fn init_model(init: Self::Init, _index: &DynamicIndex, _sender: FactorySender<Self>) -> Self {
        Self {
            id: init.id,
            title: init.title,
            original_rel_path: init.original_rel_path,
        }
    }

    fn update(&mut self, msg: Self::Input, sender: FactorySender<Self>) {
        match msg {
            TrashRowMsg::RestoreClicked => {
                let _ = sender.output(TrashRowOutput::RestoreFromTrash(self.id.clone()));
            }
            TrashRowMsg::DeleteClicked => {
                let _ = sender.output(TrashRowOutput::DeleteFromTrash(self.id.clone()));
            }
        }
    }
}
