# Changelog

Semua perubahan penting pada proyek ini akan didokumentasikan di berkas ini.

Format mengikuti [Keep a Changelog](https://keepachangelog.com/id/1.1.0/),
dan proyek ini menggunakan [Semantic Versioning](https://semver.org/lang/id/).

## [Unreleased]

### Ditambahkan
- File lisensi: `LICENSE-MIT` untuk `loom-core` dan `LICENSE-GPL-3.0` untuk
  `loom-app`, beserta salinan per-crate.
- `CHANGELOG.md`, `CONTRIBUTING.md`, dan `docs/IMPROVEMENT_PLAN.md`.
- Template issue (bug report & feature request) dan template pull request
  di `.github/`.
- Bagian "Tangkapan Layar" di README dan panduan pengambilan screenshot di
  `docs/screenshots/README.md`.

### Diubah
- README: status pengembangan diluruskan menjadi **0.1.0 (Alpha)** sesuai
  `Cargo.toml`. Fitur Fase 1–4 pada peta jalan dinyatakan *terimplementasi*,
  bukan telah dirilis sebagai versi stabil 1.0.
- `Cargo.toml`: alasan pin eksak `docx-rs = "=0.4.19"` didokumentasikan
  sebagai komentar (tanpa mengubah versi).

### Diperbaiki
- `crates/loom-app/src/app.rs`: `expect("local conflict view")` pada dialog
  konflik simpan diganti `let-else` defensif agar tidak panic bila loop
  panel berubah. Perilaku normal tidak berubah. Perlu `cargo check`.

### Refactor (tanpa ubah perilaku)
- Ekstraksi langkah 1 pemecahan `app.rs`: enum `AppTheme`, `CenterState`,
  `InspectorTab` dan helper `non_empty_trimmed`, `vault_contains` dipindah
  ke `crates/loom-app/src/state.rs` (modul baru tanpa GTK). Perlu
  `cargo check`.
- Ekstraksi langkah 2: `popdown_parent_popover`, `confirm_trash`,
  `build_lore_popover`, `build_snapshot_popover`, `build_targets_popover`
  dipindah ke `crates/loom-app/src/popovers.rs`. `app.rs` kini 5.277 baris
  (dari 5.589). Perlu `cargo check`.
- Ekstraksi langkah 3: `InspectorControls` (beserta helper `buffer_text`)
  dipindah ke `crates/loom-app/src/inspector_controls.rs`, dan
  `QuickSwitcherWidgets` ke `crates/loom-app/src/quick_switcher.rs`.
  `app.rs` kini 5.010 baris (−10,3% dari 5.589). Perlu `cargo check`.
- Ekstraksi langkah 4: enum `AppMsg` (153 baris) dipindah ke
  `crates/loom-app/src/messages.rs` dan di-re-export `pub use` dari `app.rs`,
  sehingga seluruh pemanggil lama tidak berubah. `app.rs` kini 4.860 baris
  (−13% dari 5.589). Perlu `cargo check`.
- Perbaikan ikutan: `buffer_text` dijadikan `pub(crate)` dan import yang
  tidak terpakai (`CompileFormat`, `CompileOptions`) dibersihkan dari
  `app.rs`.
- Ekstraksi langkah 5: sembilan fungsi presentasi murni (`chapter_display`,
  `save_state_label`, `total_words`, `goal_words`, `goal_fraction`,
  `short_path`, `author_line`, `stats_line`, `project_subtitle`) dipindah ke
  `crates/loom-app/src/text_summary.rs`; method `App` hanya meneruskan.
  `app.rs` kini 4.790 baris (-14,3% dari 5.589).

### Ditambahkan
- `scripts/check-sample-vault.py`: validator `examples/sample-vault` tanpa
  dependensi (khusus stdlib). Memeriksa blok frontmatter, `id` ULID yang unik,
  setiap `[[WikiLink]]` menunjuk judul yang ada, dan `manuscript_order` di
  `.loom/project.toml` menunjuk berkas nyata. Diuji dua arah: vault contoh lolos
  (7 berkas, 0 error), dan vault rusak buatan sengaja tertangkap.
- Langkah CI baru "Validate sample vault (dogfooding)" agar vault contoh tidak
  diam-diam rusak saat fitur berubah.

### Test
- Modul `text_summary.rs` menambah 4 unit test pertama di crate `loom-app`
  (label status simpan, fallback nama bab, nilai default tanpa vault).
  Butuh `cargo test --workspace` untuk dijalankan.

### Dokumentasi audit (Batch 2)
- Tambah `docs/AUDIT_BATCH2.md`: hasil audit `unwrap`/`expect` (hanya 11
  titik di kode produksi, 10 aman), audit dependensi (termasuk temuan
  `Cargo.lock` belum di-commit), dan peta + urutan pecah `app.rs`.
- Tambah `scripts/verify-batch2.sh` untuk menjalankan fmt, clippy, test,
  dan generate `Cargo.lock` di mesin dengan Rust + GTK4.

## [0.1.0] - 2026-12-04

Rilis awal (alpha). Seluruh kode masuk melalui merge PR #2
("Improve writing workspace, Binder, and save safety").

### Ditambahkan
- Workspace Cargo `loom-core` (engine murni Rust) dan `loom-app`
  (GTK4 + Libadwaita + Relm4 + GtkSourceView 5).
- Local-first vault Markdown, Binder dengan urutan ULID, indeks SQLite
  `[[WikiLinks]]`/`#tags`/`Backlinks`, file watcher (`notify`), soft-delete
  `.loom/trash/`, dan snapshot lokal.
- Editor Hybrid Live-Preview, Focus Mode, Typewriter Scrolling, Smart
  Typography, Scrivenings (Continuous Mode), Split View, dan Corkboard View.
- The Compiler ke `.epub`, `.pdf` (Typst + fallback PDF 1.7 murni Rust),
  `.docx`, `.md`, dan `.typ`.
- Lokalisasi Bahasa Indonesia & English, manifest Flatpak, berkas `.desktop`,
  AppStream MetaInfo, dan ikon SVG di `packaging/`.
- Contoh vault `examples/sample-vault` ("Lautan Kabut Utara").
- CI GitHub Actions: clippy, test di Xvfb, smoke-launch GUI, dan validasi
  metadata Freedesktop/AppStream.

[Unreleased]: https://github.com/Indrawan007/Loom/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/Indrawan007/Loom/releases/tag/v0.1.0
