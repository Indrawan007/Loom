use loom_core::{CompileFormat, CompileOptions, CompilePreset, Vault};
use relm4::adw;
use relm4::adw::prelude::*;
use relm4::gtk;
use relm4::gtk::gio;
use relm4::ComponentSender;

use crate::app::{App, AppMsg};
use crate::i18n::{format_count, UiLocale};

/// Opens the modal Manuscript Compiler & Book Export dialog (`Ctrl+Shift+E`).
pub fn show_compiler_dialog(
    parent: &adw::ApplicationWindow,
    vault: &Vault,
    locale: UiLocale,
    sender: &ComponentSender<App>,
) {
    let chapter_count = vault.manuscript_chapters().len();
    let scene_count = vault.manuscript_scenes(None).len();
    let word_count = vault.manuscript_word_count();

    let win = adw::Window::builder()
        .transient_for(parent)
        .modal(true)
        .default_width(520)
        .title(locale.tr("Ekspor Naskah", "Export Manuscript"))
        .build();

    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    toolbar.add_top_bar(&header);

    let scroller = gtk::ScrolledWindow::new();
    scroller.set_hscrollbar_policy(gtk::PolicyType::Never);
    scroller.set_propagate_natural_height(true);
    scroller.set_max_content_height(560);

    let form = gtk::Box::new(gtk::Orientation::Vertical, 12);
    form.set_margin_top(8);
    form.set_margin_bottom(20);
    form.set_margin_start(20);
    form.set_margin_end(20);

    // Clean summary card (no emojis)
    let banner = gtk::Box::new(gtk::Orientation::Vertical, 4);
    banner.add_css_class("inspector-card");
    let banner_title = gtk::Label::new(Some(&match locale {
        UiLocale::Id => format!(
            "{} Bab  ·  {} Adegan  ·  {} Kata",
            chapter_count,
            scene_count,
            format_count(word_count, locale)
        ),
        UiLocale::En => format!(
            "{} Chapters  ·  {} Scenes  ·  {} Words",
            chapter_count,
            scene_count,
            format_count(word_count, locale)
        ),
    }));
    banner_title.set_halign(gtk::Align::Start);
    banner_title.add_css_class("binder-project-title");

    let banner_sub = gtk::Label::new(Some(locale.tr(
        "Seluruh [[WikiLinks]] otomatis dibersihkan ke teks prosa dan catatan penulis pribadi dikecualikan.",
        "All [[WikiLinks]] are resolved to clean prose and private author notes are excluded.",
    )));
    banner_sub.set_halign(gtk::Align::Start);
    banner_sub.set_wrap(true);
    banner_sub.add_css_class("inspector-stat-label");

    banner.append(&banner_title);
    banner.append(&banner_sub);
    form.append(&banner);

    // Section 1: Book Metadata
    let meta_card = gtk::Box::new(gtk::Orientation::Vertical, 8);
    meta_card.add_css_class("inspector-card");

    let meta_hdr = gtk::Label::new(Some(locale.tr("METADATA BUKU", "BOOK METADATA")));
    meta_hdr.set_halign(gtk::Align::Start);
    meta_hdr.add_css_class("section-heading");
    meta_card.append(&meta_hdr);

    let title_entry = gtk::Entry::new();
    title_entry.set_text(&vault.config.book.title);
    title_entry.set_placeholder_text(Some(locale.tr("Judul Novel", "Novel Title")));
    meta_card.append(&labeled_row(locale.tr("Judul Buku", "Book Title"), &title_entry));

    let subtitle_entry = gtk::Entry::new();
    subtitle_entry.set_text(&vault.config.book.subtitle);
    subtitle_entry.set_placeholder_text(Some(locale.tr(
        "Opsional (mis. Sebuah Novel)",
        "Optional (e.g. A Novel)",
    )));
    meta_card.append(&labeled_row(locale.tr("Subjudul", "Subtitle"), &subtitle_entry));

    let author_entry = gtk::Entry::new();
    author_entry.set_text(&vault.config.book.author);
    author_entry.set_placeholder_text(Some(locale.tr("Nama Penulis", "Author Name")));
    meta_card.append(&labeled_row(locale.tr("Penulis", "Author"), &author_entry));

    let book_lang_dd = gtk::DropDown::from_strings(&["Bahasa Indonesia (id)", "English (en)"]);
    if vault.config.book.language.trim().starts_with("en") {
        book_lang_dd.set_selected(1);
    } else {
        book_lang_dd.set_selected(0);
    }
    book_lang_dd.set_hexpand(true);
    meta_card.append(&labeled_row(
        locale.tr("Bahasa Naskah", "Book Language"),
        &book_lang_dd,
    ));

    form.append(&meta_card);

    // Section 2: Format & Preset
    let fmt_card = gtk::Box::new(gtk::Orientation::Vertical, 8);
    fmt_card.add_css_class("inspector-card");

    let fmt_hdr = gtk::Label::new(Some(locale.tr(
        "FORMAT & TATA LETAK CETAK",
        "EXPORT FORMAT & PRINT PRESET",
    )));
    fmt_hdr.set_halign(gtk::Align::Start);
    fmt_hdr.add_css_class("section-heading");
    fmt_card.append(&fmt_hdr);

    let format_dd = gtk::DropDown::from_strings(&match locale {
        UiLocale::Id => [
            "EPUB (.epub) — eBook Standar",
            "PDF (.pdf) — Buku Siap Cetak",
            "DOCX (.docx) — Microsoft Word / LibreOffice",
            "Markdown (.md) — Naskah Tunggal Bersih",
            "Typst (.typ) — Kode Tata Letak Percetakan",
        ],
        UiLocale::En => [
            "EPUB (.epub) — Standard eBook",
            "PDF (.pdf) — Print-Ready Book",
            "DOCX (.docx) — Microsoft Word / LibreOffice",
            "Markdown (.md) — Clean Single Manuscript",
            "Typst (.typ) — Typesetting Source",
        ],
    });
    format_dd.set_selected(1); // Default to PDF or EPUB — PDF is thrilling to test!
    format_dd.set_hexpand(true);
    fmt_card.append(&labeled_row(
        locale.tr("Format Berkas", "File Format"),
        &format_dd,
    ));

    let preset_dd = gtk::DropDown::from_strings(&match locale {
        UiLocale::Id => [
            "Trade Paperback (5.5\" × 8.5\" — Buku Cetak)",
            "Novel Indonesia A5 (14.8 × 21 cm)",
            "Standard Manuscript (8.5\" × 11\" — Courier Spasi Ganda)",
        ],
        UiLocale::En => [
            "Trade Paperback (5.5\" × 8.5\" — Print Book)",
            "Indonesian Novel A5 (14.8 × 21 cm)",
            "Standard Manuscript (8.5\" × 11\" — Double-Spaced Courier)",
        ],
    });
    preset_dd.set_selected(0);
    preset_dd.set_hexpand(true);
    fmt_card.append(&labeled_row(
        locale.tr("Preset Ukuran", "Layout Preset"),
        &preset_dd,
    ));

    let dinkus_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let dinkus_entry = gtk::Entry::new();
    dinkus_entry.set_text("*  *  *");
    dinkus_entry.set_hexpand(true);
    dinkus_box.append(&dinkus_entry);

    for sym in ["*  *  *", "✦  ✦  ✦", "— ✦ —", "#"] {
        let btn = gtk::Button::with_label(sym);
        btn.add_css_class("flat");
        let entry_cl = dinkus_entry.clone();
        let sym_str = sym.to_string();
        btn.connect_clicked(move |_| {
            entry_cl.set_text(&sym_str);
        });
        dinkus_box.append(&btn);
    }
    fmt_card.append(&labeled_row(
        locale.tr("Pemisah Adegan", "Scene Dinkus"),
        &dinkus_box,
    ));

    form.append(&fmt_card);

    // Section 3: Options
    let opts_card = gtk::Box::new(gtk::Orientation::Vertical, 6);
    opts_card.add_css_class("inspector-card");

    let opts_hdr = gtk::Label::new(Some(locale.tr("OPSI KOMPILASI", "COMPILATION OPTIONS")));
    opts_hdr.set_halign(gtk::Align::Start);
    opts_hdr.add_css_class("section-heading");
    opts_card.append(&opts_hdr);

    let chk_title_page = gtk::CheckButton::with_label(locale.tr(
        "Sertakan Halaman Judul Otomatis",
        "Include Automatic Title Page",
    ));
    chk_title_page.set_active(true);

    let chk_toc = gtk::CheckButton::with_label(locale.tr(
        "Sertakan Daftar Isi (Table of Contents)",
        "Include Table of Contents",
    ));
    chk_toc.set_active(true);

    let chk_auto_num = gtk::CheckButton::with_label(locale.tr(
        "Penomoran Bab Otomatis (Bab 1, Bab 2, ...)",
        "Automatic Chapter Numbering (Chapter 1, 2, ...)",
    ));
    chk_auto_num.set_active(true);

    let chk_strip_tags = gtk::CheckButton::with_label(locale.tr(
        "Bersihkan Tagar (#tag) dari Teks Ekspor",
        "Strip Inline #tags from Exported Prose",
    ));
    chk_strip_tags.set_active(true);

    opts_card.append(&chk_title_page);
    opts_card.append(&chk_toc);
    opts_card.append(&chk_auto_num);
    opts_card.append(&chk_strip_tags);
    form.append(&opts_card);

    // Action buttons
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    actions.set_halign(gtk::Align::End);
    actions.set_margin_top(4);

    let cancel_btn = gtk::Button::with_label(locale.tr("Batal", "Cancel"));
    {
        let win_weak = win.downgrade();
        cancel_btn.connect_clicked(move |_| {
            if let Some(w) = win_weak.upgrade() {
                w.close();
            }
        });
    }

    let export_btn = gtk::Button::with_label(locale.tr("Ekspor Naskah...", "Export Manuscript..."));
    export_btn.add_css_class("suggested-action");
    export_btn.set_sensitive(scene_count > 0);

    {
        let tx = sender.input_sender().clone();
        let win_cl = win.clone();
        let parent_cl = parent.clone();
        let vault_root = vault.root.clone();
        export_btn.connect_clicked(move |_| {
            let fmt = CompileFormat::from_index(format_dd.selected());
            let preset = CompilePreset::from_index(preset_dd.selected());
            let lang = if book_lang_dd.selected() == 1 {
                "en".to_string()
            } else {
                "id".to_string()
            };
            let title_val = {
                let raw = title_entry.text().trim().to_string();
                if raw.is_empty() {
                    "Novel".to_string()
                } else {
                    raw
                }
            };

            let options = CompileOptions {
                title: title_val.clone(),
                subtitle: subtitle_entry.text().trim().to_string(),
                author: author_entry.text().trim().to_string(),
                language: lang,
                preset,
                dinkus: dinkus_entry.text().to_string(),
                include_title_page: chk_title_page.is_active(),
                include_toc: chk_toc.is_active(),
                auto_number_chapters: chk_auto_num.is_active(),
                strip_hashtags: chk_strip_tags.is_active(),
            };

            let suggested = format!("{}.{}", slugify_filename(&title_val), fmt.extension());
            let save_dialog = gtk::FileDialog::builder()
                .title(locale.tr("Simpan Berkas Ekspor Naskah", "Save Exported Manuscript"))
                .modal(true)
                .initial_name(&suggested)
                .build();
            save_dialog.set_initial_folder(Some(&gio::File::for_path(&vault_root)));

            let tx_inner = tx.clone();
            let win_weak = win_cl.downgrade();
            save_dialog.save(Some(&parent_cl), gio::Cancellable::NONE, move |res| {
                if let Ok(file) = res {
                    if let Some(output_path) = file.path() {
                        let _ = tx_inner.send(AppMsg::RunCompileExport {
                            options,
                            format: fmt,
                            output_path,
                        });
                        if let Some(w) = win_weak.upgrade() {
                            w.close();
                        }
                    }
                }
            });
        });
    }

    actions.append(&cancel_btn);
    actions.append(&export_btn);
    form.append(&actions);

    scroller.set_child(Some(&form));
    toolbar.set_content(Some(&scroller));
    win.set_content(Some(&toolbar));
    win.present();
}

/// Opens the modal Project & Vault Settings dialog (`Pengaturan Proyek & Vault`).
pub fn show_project_settings_dialog(
    parent: &adw::ApplicationWindow,
    vault: &Vault,
    locale: UiLocale,
    sender: &ComponentSender<App>,
) {
    let chapter_count = vault.manuscript_chapters().len();
    let scene_count = vault.manuscript_scenes(None).len();
    let lore_count = vault
        .entries
        .iter()
        .filter(|e| e.section == loom_core::VaultSection::Worldbuilding)
        .count();
    let word_count = vault.manuscript_word_count();

    let win = adw::Window::builder()
        .transient_for(parent)
        .modal(true)
        .default_width(490)
        .title(locale.tr("Pengaturan Proyek & Vault", "Project & Vault Settings"))
        .build();

    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    toolbar.add_top_bar(&header);

    let scroller = gtk::ScrolledWindow::new();
    scroller.set_hscrollbar_policy(gtk::PolicyType::Never);
    scroller.set_propagate_natural_height(true);
    scroller.set_max_content_height(520);

    let form = gtk::Box::new(gtk::Orientation::Vertical, 12);
    form.set_margin_top(8);
    form.set_margin_bottom(20);
    form.set_margin_start(20);
    form.set_margin_end(20);

    // 1. Vault Overview Card
    let vault_card = gtk::Box::new(gtk::Orientation::Vertical, 6);
    vault_card.add_css_class("vault-summary-card");

    let vault_hdr = gtk::Label::new(Some(locale.tr("LOKASI & STRUKTUR VAULT", "VAULT DIRECTORY")));
    vault_hdr.set_halign(gtk::Align::Start);
    vault_hdr.add_css_class("section-heading");
    vault_card.append(&vault_hdr);

    let path_str = vault.root.display().to_string();
    let path_lbl = gtk::Label::new(Some(&path_str));
    path_lbl.set_halign(gtk::Align::Start);
    path_lbl.set_selectable(true);
    path_lbl.set_wrap(true);
    path_lbl.add_css_class("vault-path-label");
    vault_card.append(&path_lbl);

    let stats_line = match locale {
        UiLocale::Id => format!(
            "{} Bab  ·  {} Adegan  ·  {} Catatan Dunia  ·  {} Kata",
            chapter_count,
            scene_count,
            lore_count,
            format_count(word_count, locale)
        ),
        UiLocale::En => format!(
            "{} Chapters  ·  {} Scenes  ·  {} World Notes  ·  {} Words",
            chapter_count,
            scene_count,
            lore_count,
            format_count(word_count, locale)
        ),
    };
    let stats_lbl = gtk::Label::new(Some(&stats_line));
    stats_lbl.set_halign(gtk::Align::Start);
    stats_lbl.add_css_class("inspector-stat-inline");
    vault_card.append(&stats_lbl);
    form.append(&vault_card);

    // 2. Book Identity & Metadata Card
    let meta_card = gtk::Box::new(gtk::Orientation::Vertical, 8);
    meta_card.add_css_class("inspector-card");

    let meta_hdr = gtk::Label::new(Some(locale.tr("IDENTITAS BUKU", "BOOK IDENTITY")));
    meta_hdr.set_halign(gtk::Align::Start);
    meta_hdr.add_css_class("section-heading");
    meta_card.append(&meta_hdr);

    let title_entry = gtk::Entry::new();
    title_entry.set_text(&vault.config.book.title);
    title_entry.set_hexpand(true);
    title_entry.set_placeholder_text(Some(locale.tr("Judul Novel", "Novel Title")));
    meta_card.append(&labeled_row(
        locale.tr("Judul Buku", "Book Title"),
        &title_entry,
    ));

    let subtitle_entry = gtk::Entry::new();
    subtitle_entry.set_text(&vault.config.book.subtitle);
    subtitle_entry.set_hexpand(true);
    subtitle_entry.set_placeholder_text(Some(locale.tr(
        "Opsional (mis. Sebuah Novel)",
        "Optional (e.g. A Novel)",
    )));
    meta_card.append(&labeled_row(
        locale.tr("Subjudul", "Subtitle"),
        &subtitle_entry,
    ));

    let author_entry = gtk::Entry::new();
    author_entry.set_text(&vault.config.book.author);
    author_entry.set_hexpand(true);
    author_entry.set_placeholder_text(Some(locale.tr("Nama Penulis", "Author Name")));
    meta_card.append(&labeled_row(
        locale.tr("Penulis", "Author"),
        &author_entry,
    ));

    let book_lang_dd = gtk::DropDown::from_strings(&["Bahasa Indonesia (id)", "English (en)"]);
    if vault.config.book.language.trim().starts_with("en") {
        book_lang_dd.set_selected(1);
    } else {
        book_lang_dd.set_selected(0);
    }
    book_lang_dd.set_hexpand(true);
    meta_card.append(&labeled_row(
        locale.tr("Bahasa Naskah", "Book Language"),
        &book_lang_dd,
    ));
    form.append(&meta_card);

    // 3. Writing Goals Card
    let goals_card = gtk::Box::new(gtk::Orientation::Vertical, 8);
    goals_card.add_css_class("inspector-card");

    let goals_hdr = gtk::Label::new(Some(locale.tr("TARGET PENULISAN", "WRITING TARGETS")));
    goals_hdr.set_halign(gtk::Align::Start);
    goals_hdr.add_css_class("section-heading");
    goals_card.append(&goals_hdr);

    let daily_entry = gtk::Entry::new();
    daily_entry.set_text(&vault.config.targets.daily_words.to_string());
    daily_entry.set_hexpand(true);
    goals_card.append(&labeled_row(
        locale.tr("Target Harian", "Daily Goal"),
        &daily_entry,
    ));

    let novel_entry = gtk::Entry::new();
    novel_entry.set_text(&vault.config.targets.manuscript_words.to_string());
    novel_entry.set_hexpand(true);
    goals_card.append(&labeled_row(
        locale.tr("Target Novel", "Book Goal"),
        &novel_entry,
    ));
    form.append(&goals_card);

    // Actions
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    actions.set_halign(gtk::Align::End);
    actions.set_margin_top(4);

    let cancel_btn = gtk::Button::with_label(locale.tr("Batal", "Cancel"));
    {
        let win_weak = win.downgrade();
        cancel_btn.connect_clicked(move |_| {
            if let Some(w) = win_weak.upgrade() {
                w.close();
            }
        });
    }

    let save_btn = gtk::Button::with_label(locale.tr("Simpan Pengaturan", "Save Settings"));
    save_btn.add_css_class("suggested-action");
    {
        let tx = sender.input_sender().clone();
        let win_weak = win.downgrade();
        let default_daily = vault.config.targets.daily_words;
        let default_novel = vault.config.targets.manuscript_words;
        save_btn.connect_clicked(move |_| {
            let title_raw = title_entry.text().trim().to_string();
            let title = if title_raw.is_empty() {
                "Novel".to_string()
            } else {
                title_raw
            };
            let subtitle = subtitle_entry.text().trim().to_string();
            let author = author_entry.text().trim().to_string();
            let language = if book_lang_dd.selected() == 1 {
                "en".to_string()
            } else {
                "id".to_string()
            };
            let daily_words = daily_entry
                .text()
                .trim()
                .replace(['.', ','], "")
                .parse::<usize>()
                .unwrap_or(default_daily);
            let manuscript_words = novel_entry
                .text()
                .trim()
                .replace(['.', ','], "")
                .parse::<usize>()
                .unwrap_or(default_novel);

            let _ = tx.send(AppMsg::SaveProjectSettings {
                title,
                subtitle,
                author,
                language,
                daily_words,
                manuscript_words,
            });
            if let Some(w) = win_weak.upgrade() {
                w.close();
            }
        });
    }

    actions.append(&cancel_btn);
    actions.append(&save_btn);
    form.append(&actions);

    scroller.set_child(Some(&form));
    toolbar.set_content(Some(&scroller));
    win.set_content(Some(&toolbar));
    win.present();
}

fn labeled_row(label_str: &str, control: &impl IsA<gtk::Widget>) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let lbl = gtk::Label::new(Some(label_str));
    lbl.set_width_chars(15);
    lbl.set_xalign(0.0);
    lbl.add_css_class("frontmatter-prop-key");
    row.append(&lbl);
    row.append(control);
    row
}

fn slugify_filename(title: &str) -> String {
    let raw: String = title
        .chars()
        .map(|c| {
            if c.is_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let clean = raw
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if clean.is_empty() {
        "naskah-loom".to_string()
    } else {
        clean
    }
}
