use std::path::PathBuf;

use loom_core::SceneStatus;
use relm4::factory::{DynamicIndex, FactoryComponent, FactorySender};
use relm4::gtk::gdk;
use relm4::gtk::prelude::*;
use relm4::{gtk, RelmWidgetExt};


#[derive(Debug, Clone)]
pub struct BinderItemInit {
    pub path: PathBuf,
    pub title: String,
    pub group: String,
    pub group_display: String,
    pub show_group_header: bool,
    pub is_manuscript: bool,
    pub is_empty_chapter: bool,
    pub words: usize,
    pub status: Option<SceneStatus>,
    pub is_active: bool,
}

#[derive(Debug, Clone)]
pub enum BinderItemMsg {
    SetActive(bool),
    UpdateMeta {
        title: String,
        words: usize,
        status: Option<SceneStatus>,
    },
    RowClicked,
    ChapterHeaderClicked,
    ChapterCorkboardClicked,
    RenameChapterClicked,
    AddSceneClicked,
    DeleteChapterClicked,
    DeleteSceneClicked,
    MoveUpClicked,
    MoveDownClicked,
    DroppedOntoMe(PathBuf),
}

#[derive(Debug, Clone)]
pub enum BinderOutput {
    OpenEntry(PathBuf),
    OpenChapterScrivenings(String),
    OpenChapterCorkboard(String),
    RenameChapter(String),
    AddScene(String),
    DeleteChapter(String),
    DeleteScene(PathBuf),
    ReorderEntry { dragged: PathBuf, target: PathBuf },
    MoveByOffset { path: PathBuf, offset: isize },
}

#[derive(Debug)]
pub struct BinderItem {
    pub path: PathBuf,
    pub title: String,
    pub group: String,
    pub group_display: String,
    pub show_group_header: bool,
    pub is_manuscript: bool,
    pub is_empty_chapter: bool,
    pub words: usize,
    pub status: Option<SceneStatus>,
    pub is_active: bool,
}

#[relm4::factory(pub)]
impl FactoryComponent for BinderItem {
    type Init = BinderItemInit;
    type Input = BinderItemMsg;
    type Output = BinderOutput;
    type CommandOutput = ();
    type ParentWidget = gtk::Box;

    view! {
        root = gtk::Box {
            set_orientation: gtk::Orientation::Vertical,
            set_spacing: 1,

            // Clickable Chapter Header row for Manuscript (Scrivenings + Corkboard)
            gtk::Box {
                #[watch]
                set_visible: self.show_group_header && self.is_manuscript,
                set_orientation: gtk::Orientation::Horizontal,
                set_spacing: 2,

                gtk::Button {
                    add_css_class: "flat",
                    add_css_class: "chapter-header-btn",
                    set_hexpand: true,
                    set_tooltip_text: Some("Buka bab dalam Scrivenings · F2 untuk mengganti nama"),
                    connect_clicked => BinderItemMsg::ChapterHeaderClicked,
                    add_controller = gtk::EventControllerKey {
                        connect_key_pressed[sender] => move |_, key, _, _| {
                            if key == gdk::Key::F2 {
                                sender.input(BinderItemMsg::RenameChapterClicked);
                                return relm4::gtk::glib::Propagation::Stop;
                            }
                            relm4::gtk::glib::Propagation::Proceed
                        },
                    },

                    gtk::Box {
                        set_orientation: gtk::Orientation::Horizontal,
                        set_spacing: 6,

                        gtk::Image {
                            set_icon_name: Some("folder-documents-symbolic"),
                            set_pixel_size: 13,
                            set_opacity: 0.62,
                        },

                        gtk::Label {
                            #[watch]
                            set_label: &self.group_display,
                            set_hexpand: true,
                            set_halign: gtk::Align::Start,
                            set_ellipsize: gtk::pango::EllipsizeMode::End,
                            add_css_class: "group-heading",
                        },
                    },
                },

                gtk::Button {
                    set_icon_name: "list-add-symbolic",
                    add_css_class: "flat",
                    add_css_class: "compact-icon-btn",
                    set_valign: gtk::Align::Center,
                    set_tooltip_text: Some("Tambah adegan ke bab ini"),
                    connect_clicked => BinderItemMsg::AddSceneClicked,
                },

                gtk::Button {
                    set_icon_name: "document-edit-symbolic",
                    add_css_class: "flat",
                    add_css_class: "compact-icon-btn",
                    set_valign: gtk::Align::Center,
                    set_tooltip_text: Some("Ganti nama bab"),
                    connect_clicked => BinderItemMsg::RenameChapterClicked,
                },

                gtk::Button {
                    set_icon_name: "user-trash-symbolic",
                    add_css_class: "flat",
                    add_css_class: "compact-icon-btn",
                    set_valign: gtk::Align::Center,
                    set_tooltip_text: Some("Hapus bab (pindahkan semua adegan ke Trash)"),
                    connect_clicked => BinderItemMsg::DeleteChapterClicked,
                },

                gtk::Button {
                    set_icon_name: "view-grid-symbolic",
                    add_css_class: "flat",
                    add_css_class: "compact-icon-btn",
                    set_valign: gtk::Align::Center,
                    set_tooltip_text: Some("Buka bab ini di Corkboard"),
                    connect_clicked => BinderItemMsg::ChapterCorkboardClicked,
                },
            },

            // Clean Category Header for Worldbuilding
            gtk::Label {
                #[watch]
                set_visible: self.show_group_header && !self.is_manuscript,
                #[watch]
                set_label: &self.group_display,
                set_halign: gtk::Align::Start,
                set_ellipsize: gtk::pango::EllipsizeMode::End,
                add_css_class: "group-heading",
                add_css_class: "binder-category-label",
            },

            // Entry Row + GTK4 Native Drag-and-Drop Reordering
            gtk::Box {
                set_visible: !self.is_empty_chapter,
                set_orientation: gtk::Orientation::Horizontal,
                set_spacing: 1,

                add_controller = gtk::DragSource {
                    set_actions: if self.is_manuscript {
                        gdk::DragAction::MOVE
                    } else {
                        gdk::DragAction::empty()
                    },
                    set_content: Some(&gdk::ContentProvider::for_value(
                        &self.path.to_string_lossy().to_string().to_value()
                    )),
                },

                add_controller = gtk::DropTarget {
                    set_actions: gdk::DragAction::MOVE,
                    set_types: &[String::static_type()],
                    connect_drop[sender] => move |_widget, value, _x, _y| {
                        if let Ok(dragged_str) = value.get::<String>() {
                            sender.input(BinderItemMsg::DroppedOntoMe(PathBuf::from(dragged_str)));
                            return true;
                        }
                        false
                    },
                },

                gtk::Button {
                    add_css_class: "flat",
                    add_css_class: "binder-row-btn",
                    #[watch]
                    set_class_active: ("binder-row-active", self.is_active),
                    set_hexpand: true,
                    connect_clicked => BinderItemMsg::RowClicked,

                    gtk::Box {
                        set_orientation: gtk::Orientation::Horizontal,
                        set_spacing: 8,

                        gtk::Label {
                            #[watch]
                            set_visible: self.status.is_some(),
                            set_label: "●",
                            #[watch]
                            set_tooltip_text: self.status.map(|s| s.label()),
                            add_css_class: "status-dot",
                            #[watch]
                            set_class_active: ("status-todo", self.status == Some(SceneStatus::ToDo)),
                            #[watch]
                            set_class_active: ("status-draft", self.status == Some(SceneStatus::FirstDraft)),
                            #[watch]
                            set_class_active: ("status-revised", self.status == Some(SceneStatus::Revised)),
                            #[watch]
                            set_class_active: ("status-final", self.status == Some(SceneStatus::Final)),
                        },

                        gtk::Label {
                            #[watch]
                            set_label: &self.title,
                            set_hexpand: true,
                            set_halign: gtk::Align::Start,
                            set_ellipsize: gtk::pango::EllipsizeMode::End,
                        },

                        gtk::Label {
                            #[watch]
                            set_visible: !self.is_active || !self.is_manuscript,
                            #[watch]
                            set_label: &format!("{}", self.words),
                            add_css_class: "word-pill",
                            set_tooltip_text: Some("Jumlah kata"),
                        },
                    },
                },

                gtk::Button {
                    #[watch]
                    set_visible: self.is_active && self.is_manuscript,
                    set_icon_name: "user-trash-symbolic",
                    add_css_class: "flat",
                    add_css_class: "compact-icon-btn",
                    set_valign: gtk::Align::Center,
                    set_tooltip_text: Some("Hapus adegan (pindahkan ke Trash)"),
                    connect_clicked => BinderItemMsg::DeleteSceneClicked,
                },

                gtk::Button {
                    #[watch]
                    set_visible: self.is_active && self.is_manuscript,
                    set_icon_name: "go-up-symbolic",
                    add_css_class: "flat",
                    add_css_class: "compact-icon-btn",
                    set_valign: gtk::Align::Center,
                    set_tooltip_text: Some("Geser adegan ke atas"),
                    connect_clicked => BinderItemMsg::MoveUpClicked,
                },

                gtk::Button {
                    #[watch]
                    set_visible: self.is_active && self.is_manuscript,
                    set_icon_name: "go-down-symbolic",
                    add_css_class: "flat",
                    add_css_class: "compact-icon-btn",
                    set_valign: gtk::Align::Center,
                    set_tooltip_text: Some("Geser adegan ke bawah"),
                    connect_clicked => BinderItemMsg::MoveDownClicked,
                },
            },
        }
    }

    fn init_model(init: Self::Init, _index: &DynamicIndex, _sender: FactorySender<Self>) -> Self {
        let group_display = init.group_display;
        Self {
            path: init.path,
            title: init.title,
            group: init.group,
            group_display,
            show_group_header: init.show_group_header,
            is_manuscript: init.is_manuscript,
            is_empty_chapter: init.is_empty_chapter,
            words: init.words,
            status: init.status,
            is_active: init.is_active,
        }
    }

    fn update(&mut self, msg: Self::Input, sender: FactorySender<Self>) {
        match msg {
            BinderItemMsg::SetActive(active) => {
                self.is_active = active;
            }
            BinderItemMsg::UpdateMeta {
                title,
                words,
                status,
            } => {
                self.title = title;
                self.words = words;
                self.status = status;
            }
            BinderItemMsg::RowClicked => {
                let _ = sender.output(BinderOutput::OpenEntry(self.path.clone()));
            }
            BinderItemMsg::ChapterHeaderClicked => {
                let _ = sender.output(BinderOutput::OpenChapterScrivenings(self.group.clone()));
            }
            BinderItemMsg::RenameChapterClicked => {
                let _ = sender.output(BinderOutput::RenameChapter(self.group.clone()));
            }
            BinderItemMsg::DeleteChapterClicked => {
                let _ = sender.output(BinderOutput::DeleteChapter(self.group.clone()));
            }
            BinderItemMsg::DeleteSceneClicked => {
                let _ = sender.output(BinderOutput::DeleteScene(self.path.clone()));
            }
            BinderItemMsg::AddSceneClicked => {
                let _ = sender.output(BinderOutput::AddScene(self.group.clone()));
            }
            BinderItemMsg::ChapterCorkboardClicked => {
                let _ = sender.output(BinderOutput::OpenChapterCorkboard(self.group.clone()));
            }
            BinderItemMsg::MoveUpClicked => {
                let _ = sender.output(BinderOutput::MoveByOffset {
                    path: self.path.clone(),
                    offset: -1,
                });
            }
            BinderItemMsg::MoveDownClicked => {
                let _ = sender.output(BinderOutput::MoveByOffset {
                    path: self.path.clone(),
                    offset: 1,
                });
            }
            BinderItemMsg::DroppedOntoMe(dragged) => {
                if self.is_manuscript && dragged != self.path {
                    let _ = sender.output(BinderOutput::ReorderEntry {
                        dragged,
                        target: self.path.clone(),
                    });
                }
            }
        }
    }
}
