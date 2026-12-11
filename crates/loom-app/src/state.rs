//! State murni aplikasi Loom (tanpa dependensi GTK).
//!
//! Modul ini diekstrak dari `app.rs` sebagai langkah pertama pemecahan
//! berkas raksasa tersebut (lihat `docs/AUDIT_BATCH2.md` §3 dan
//! `docs/IMPROVEMENT_PLAN.md` item 2.1). Isinya hanya enum state dan
//! helper murni, sehingga dapat diuji tanpa GUI.

use std::path::Path;

use loom_core::Vault;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppTheme {
    System,
    Light,
    Dark,
    Sepia,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CenterState {
    Welcome,
    EmptyVault,
    Editor,
    Scrivenings,
    Corkboard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InspectorTab {
    #[default]
    Notes,
    Links,
    Goals,
}

pub(crate) fn non_empty_trimmed(s: &str) -> Option<String> {
    let t = s.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}

pub(crate) fn vault_contains(vault: Option<&Vault>, target: &Path) -> bool {
    vault.and_then(|v| v.entry_by_path(target)).is_some()
}
