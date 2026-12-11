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
- `docs/AUDIT_BATCH2.md`: audit `unwrap`/`expect` (hanya 11 titik di kode
  produksi, 10 aman), audit dependensi, dan peta + urutan pecah `app.rs`.
- `scripts/verify-batch2.sh`: menjalankan fmt, clippy, test, dan
  generate `Cargo.lock` di mesin dengan Rust + GTK4.
- `scripts/check-sample-vault.py`: validator `examples/sample-vault` tanpa
  dependensi (khusus stdlib). Memeriksa blok frontmatter, `id` ULID yang unik,
  setiap `[[WikiLink]]` menunjuk judul yang ada, dan `manuscript_order` di
  `.loom/project.toml` menunjuk berkas nyata. Diuji dua arah: vault contoh
  lolos (7 berkas, 0 error), dan vault rusak buatan sengaja tertangkap.
- Langkah CI baru "Validate sample vault (dogfooding)" agar vault contoh tidak
  diam-diam rusak saat fitur berubah.
- `docs/RELEASE_NOTES_v0.1.0-alpha.1.md`: draf catatan rilis alpha pertama —
  metadata, checklist pra-tag, isi rilis, cara mencoba (distro & Flatpak),
  batasan jujur (termasuk PDF jalur fallback di Flatpak dan `Cargo.lock` yang
  belum di-commit), cara pengujian di CI, masalah yang sudah diketahui, dan
  perintah `gh release create`.
- `crates/loom-core/examples/bench_vault_large.rs`: generator vault sintetis
  (jumlah adegan/lore/bab dapat diatur, ULID asli, relasi `[[WikiLink]]` nyata)
  sekaligus benchmark headless untuk parse, buka vault dingin/hangat, rebuild
  indeks SQLite, quick search, hover preview, dan backlinks. Bisa mengukur vault
  yang sudah ada (`--vault`) dan menulis JSON (`--json`). Dijalankan sebagai
  smoke test di CI.
- `docs/PERFORMANCE.md`: cara mengukur performa, cara membaca hasil, metrik yang
  belum bisa diukur headless (RAM, input lag, cold start GUI), dan tiga temuan
  arsitektural (mis. `Vault::open` selalu me-rebuild seluruh indeks).
- Dokumentasi benchmark memuat peringatan eksplisit bahwa `--` wajib ada sebelum
  opsi benchmark, plus varian menjalankan `./target/release/examples/bench_vault_large`
  langsung agar tidak bergantung pada `--`.
- `bench_vault_large`: path vault kini di-escape sebelum ditulis ke JSON, supaya
  path yang memuat tanda kutip/garis miring terbalik tidak merusak berkas hasil.
- `bench_vault_large`: metrik baru `manuscript_chapters()` per panggilan, untuk
  mengukur biaya `fs::read_dir` yang dieksekusi pada setiap repaint UI.
- `docs/PERFORMANCE.md` §4: temuan keempat — `App::vault_stats_line()` dan
  `App::binder_project_subtitle()` berada di dalam `#[watch]`, jadi masing-masing
  memicu `fs::read_dir` ke `Manuscript/` pada tiap update UI (termasuk saat
  mengetik). Kandidat perbaikan: cache di `App`, segarkan saat vault berubah.
- `docs/PLATFORM_STRATEGY.md`: keputusan resmi **Linux-only hingga 1.0** beserta
  fakta portabilitas (`loom-core` 100% bebas GTK, `loom-app` terikat GTK4),
  konsekuensi teknis (mis. `typst` tidak dibundel di Flatpak sehingga jalur
  fallback PDF yang selalu dipakai), syarat sebelum porting, dan jalur teknis
  pasca-1.0. Dirujuk dari PRD §7 dan README.

### Diubah
- `crates/loom-core/Cargo.toml`: feature flag `typst-pdf` yang kosong dan tidak
  pernah dirujuk kode dihapus, diganti komentar yang menjelaskan bahwa dukungan
  Typst adalah probe runtime (`typst` di `PATH`) dengan fallback PDF murni Rust.
  PRD §3.2 diluruskan agar tidak lagi menyebut "feature flag".
- README: status pengembangan diluruskan menjadi **0.1.0 (Alpha)** sesuai
  `Cargo.toml`. Fitur Fase 1-4 pada peta jalan dinyatakan *terimplementasi*,
  bukan telah dirilis sebagai versi stabil 1.0.
- `Cargo.toml`: alasan pin eksak `docx-rs = "=0.4.19"` didokumentasikan
  sebagai komentar (tanpa mengubah versi).

### Diperbaiki
- `crates/loom-app/src/app.rs`: `expect("local conflict view")` pada dialog
  konflik simpan diganti `let-else` defensif agar tidak panic bila loop
  panel berubah. Perilaku normal tidak berubah.
- `crates/loom-app/src/text_summary.rs`: parameter `locale` yang tidak terpakai
  pada `chapter_display` dibuang (ditemukan oleh clippy `-D warnings` di CI).
- `packaging/io.github.indrawan007.Loom.yml`: `cargo build --release --locked`
  tidak akan pernah berhasil karena `Cargo.lock` belum di-commit. Flag `--locked`
  dilepas sementara dengan komentar penjelas; kembalikan setelah lockfile
  di-commit (rencana 3.8 di `docs/IMPROVEMENT_PLAN.md`).
- Typewriter Scrolling (`crates/loom-app/src/editor.rs`) tidak lagi memicu gulir
  berlebihan: permintaan gulir untuk offset kursor yang sama kini dibuang
  (`LAST_TYPEWRITER_OFFSET`, per view) dan `scroll_to_mark` dipanggil tanpa
  animasi. `connect_changed` dan `connect_cursor_position_notify` sama-sama
  memanggil fungsi ini untuk satu ketikan, sehingga sebelumnya dua animasi
  viewport bertumpuk per ketikan. Centering baris aktif tidak berubah
  (`TYPEWRITER_VERTICAL_MARGIN` tetap 260 px). Ini mengurangi salah satu pemicu
  peringatan GDK `gdk_frame_timings_discarded()` /
  `Duplicate call to gdk_frame_timings_presented()`.
- `docs/PERFORMANCE.md` §4 baru: penjelasan peringatan `Gdk-WARNING` tersebut —
  artinya, dampaknya (tidak ada, hanya pelaporan timing), cara memastikan
  sumbernya di compositor/backend render (`GSK_RENDERER=cairo`,
  `GDK_BACKEND=x11`), dan pemicu dari sisi aplikasi yang sudah dikurangi.

### Refactor (tanpa ubah perilaku)
`app.rs` dipecah bertahap dari 5.589 menjadi 4.790 baris (-14,3%), satu
tanggung jawab per langkah:

- Langkah 1: enum `AppTheme`, `CenterState`, `InspectorTab` dan helper
  `non_empty_trimmed`, `vault_contains` dipindah ke `state.rs`.
- Langkah 2: `popdown_parent_popover`, `confirm_trash`, `build_lore_popover`,
  `build_snapshot_popover`, `build_targets_popover` dipindah ke `popovers.rs`
  (`app.rs` menjadi 5.277 baris).
- Langkah 3: `InspectorControls` (beserta helper `buffer_text`) ke
  `inspector_controls.rs`, dan `QuickSwitcherWidgets` ke `quick_switcher.rs`;
  field yang dibaca `view!` dijadikan `pub(crate)` (`app.rs` menjadi 5.010).
- Langkah 4: enum `AppMsg` ke `messages.rs`, di-re-export `pub use` dari
  `app.rs` sehingga seluruh pemanggil lama tidak berubah (`app.rs` 4.860).
- Langkah 5: sembilan fungsi presentasi murni (`chapter_display`,
  `save_state_label`, `total_words`, `goal_words`, `goal_fraction`,
  `short_path`, `author_line`, `stats_line`, `project_subtitle`) ke
  `text_summary.rs` (`app.rs` menjadi 4.790).

### Test
- Modul `text_summary.rs` menambah 4 unit test pertama di crate `loom-app`
  (label status simpan, fallback nama bab, nilai default tanpa vault).

### Verifikasi
- Seluruh rangkaian CI hijau pada commit `b7d07c8`: `cargo clippy
  --workspace --all-targets -- -D warnings`, test workspace di Xvfb,
  smoke-launch GUI dengan `examples/sample-vault`, validasi
  Freedesktop/AppStream, dan validator sample vault baru.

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
