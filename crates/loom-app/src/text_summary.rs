//! Fungsi presentasi murni (tanpa GTK) untuk teks ringkasan UI.
//!
//! Diekstrak dari `impl App` di `app.rs` sebagai langkah kelima pemecahan
//! berkas itu (lihat `docs/AUDIT_BATCH2.md` §3, butir 4). Semua fungsi di sini
//! hanya membaca `Vault` + `UiLocale` dan mengembalikan `String`/angka
//! sehingga bisa diuji tanpa GUI. Perilaku tidak berubah: method `App`
//! sekarang hanya meneruskan ke fungsi-fungsi ini.

use loom_core::Vault;

use crate::i18n::{format_count, humanize_group_name, UiLocale};

/// Nama tampilan sebuah bab: judul kustom dari `project.toml`, atau nama folder
/// yang dirapikan.
pub(crate) fn chapter_display(vault: Option<&Vault>, locale: UiLocale, group: &str) -> String {
    vault
        .and_then(|v| v.config.binder.chapter_titles.get(group))
        .cloned()
        .unwrap_or_else(|| humanize_group_name(group))
}

/// Label status simpan di top bar (`""`, "Ada perubahan yang belum disimpan",
/// atau "Tersimpan").
pub(crate) fn save_state_label(locale: UiLocale, has_document: bool, any_dirty: bool) -> String {
    if !has_document {
        String::new()
    } else if any_dirty {
        locale
            .tr("Ada perubahan yang belum disimpan", "Unsaved changes")
            .to_string()
    } else {
        locale.tr("Tersimpan", "Saved").to_string()
    }
}

/// Jumlah kata seluruh manuskrip.
pub(crate) fn total_words(vault: Option<&Vault>) -> usize {
    vault.map(Vault::manuscript_word_count).unwrap_or(0)
}

/// Target kata manuskrip (minimal 1 agar tidak terjadi bagi nol).
pub(crate) fn goal_words(vault: Option<&Vault>) -> usize {
    vault
        .map(|v| v.config.targets.manuscript_words.max(1))
        .unwrap_or(80_000)
}

/// Progres target manuskrip dalam rentang `0.0..=1.0`.
pub(crate) fn goal_fraction(vault: Option<&Vault>) -> f64 {
    let ratio = total_words(vault) as f64 / goal_words(vault) as f64;
    ratio.clamp(0.0, 1.0)
}

/// Path vault dengan `$HOME` diringkas menjadi `~`.
pub(crate) fn short_path(vault: Option<&Vault>) -> String {
    let Some(vault) = vault else {
        return String::new();
    };
    let raw = vault.root.display().to_string();
    if let Ok(home) = std::env::var("HOME") {
        if !home.is_empty() {
            if let Some(rest) = raw.strip_prefix(&home) {
                return format!("~{rest}");
            }
        }
    }
    raw
}

/// Baris penulis/subjudul di halaman sambutan.
pub(crate) fn author_line(vault: Option<&Vault>, locale: UiLocale) -> String {
    let Some(vault) = vault else {
        return String::new();
    };
    let author = vault.config.book.author.trim();
    let sub = vault.config.book.subtitle.trim();
    match (!author.is_empty(), !sub.is_empty()) {
        (true, true) => format!("{sub}  ·  {author}"),
        (true, false) => format!("{} {author}", locale.tr("Oleh", "By")),
        (false, true) => sub.to_string(),
        (false, false) => locale
            .tr("Vault Markdown Lokal", "Local Markdown Vault")
            .to_string(),
    }
}

/// Baris statistik vault (bab/adegan/lore/kata) di halaman sambutan.
pub(crate) fn stats_line(vault: Option<&Vault>, locale: UiLocale) -> String {
    let Some(vault) = vault else {
        return String::new();
    };
    let chapters = vault.manuscript_chapters().len();
    let scenes = vault.manuscript_scenes(None).len();
    let lore = vault
        .entries
        .iter()
        .filter(|e| e.section == loom_core::VaultSection::Worldbuilding)
        .count();
    let words = format_count(vault.manuscript_word_count(), locale);
    match locale {
        UiLocale::Id => {
            format!("{chapters} Bab  ·  {scenes} Adegan  ·  {lore} Lore  ·  {words} Kata")
        }
        UiLocale::En => {
            format!("{chapters} Ch  ·  {scenes} Scenes  ·  {lore} Lore  ·  {words} Words")
        }
    }
}

/// Subjudul proyek di bagian atas Binder.
pub(crate) fn project_subtitle(vault: Option<&Vault>, locale: UiLocale) -> String {
    let Some(vault) = vault else {
        return String::new();
    };
    let chapters = vault.manuscript_chapters().len();
    let scenes = vault.manuscript_scenes(None).len();
    let words = format_count(vault.manuscript_word_count(), locale);
    let author = vault.config.book.author.trim();
    let counts = match locale {
        UiLocale::Id => format!("{chapters} bab · {scenes} adegan · {words} kata"),
        UiLocale::En => format!("{chapters} ch · {scenes} scenes · {words} w"),
    };
    if author.is_empty() {
        counts
    } else {
        format!("{author}  ·  {counts}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chapter_display_falls_back_to_humanized_group() {
        assert_eq!(
            chapter_display(None, UiLocale::En, "Bab-01"),
            humanize_group_name("Bab-01")
        );
    }

    #[test]
    fn save_state_label_without_document_is_empty() {
        assert_eq!(save_state_label(UiLocale::Id, false, true), "");
        assert_eq!(save_state_label(UiLocale::En, false, false), "");
    }

    #[test]
    fn save_state_label_reports_dirty_and_clean() {
        assert_eq!(
            save_state_label(UiLocale::En, true, true),
            "Unsaved changes"
        );
        assert_eq!(save_state_label(UiLocale::En, true, false), "Saved");
        assert_eq!(
            save_state_label(UiLocale::Id, true, true),
            "Ada perubahan yang belum disimpan"
        );
    }

    #[test]
    fn totals_default_when_no_vault() {
        assert_eq!(total_words(None), 0);
        assert_eq!(goal_words(None), 80_000);
        assert_eq!(goal_fraction(None), 0.0);
        assert_eq!(short_path(None), "");
        assert_eq!(author_line(None, UiLocale::Id), "");
        assert_eq!(stats_line(None, UiLocale::Id), "");
        assert_eq!(project_subtitle(None, UiLocale::Id), "");
    }
}
