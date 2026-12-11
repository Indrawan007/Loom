# Rencana Perbaikan Loom — Improvement Plan

> Daftar perbaikan ini disusun dari hasil review kode pada 11 Desember 2026.
> Dikerjakan **bertahap**: Batch 1 (fondasi repo, tanpa ubah logika) → Batch 2
> (kualitas kode) → Batch 3 (produk & rilis). Setiap batch diverifikasi terpisah
> sebelum lanjut ke batch berikutnya.
>
> Status: `[x]` selesai & terverifikasi · `[ ]` belum · `[~]` berjalan / sebagian
>
> Verifikasi kompilasi memakai CI GitHub Actions (`.github/workflows/ci.yml`)
> karena sandbox pengembangan tidak punya `cargo`. Rangkaian CI hijau pada commit
> `b7d07c8`: clippy `-D warnings`, test workspace di Xvfb, smoke-launch GUI,
> validasi packaging Freedesktop/AppStream, dan validator sample vault.

---

## Batch 1 — Fondasi Repo (tanpa ubah logika aplikasi)

| # | Perbaikan | Status |
|---|-----------|--------|
| 1.1 | Tambah file lisensi: `LICENSE-MIT` (untuk `loom-core`) dan `LICENSE-GPL-3.0` (untuk `loom-app`), plus salinan per-crate di `crates/loom-core/LICENSE` dan `crates/loom-app/LICENSE` | [x] |
| 1.2 | Jujurkan status versi di README: ganti klaim "V1.0 — Fase 1–4 Selesai" menjadi "0.1.0 (Alpha)" sesuai `Cargo.toml`, dengan catatan fitur Fase 1–4 *terimplementasi* bukan *dirilis stabil* | [x] |
| 1.3 | Tambah `CHANGELOG.md` (format Keep a Changelog) | [x] |
| 1.4 | Tambah `CONTRIBUTING.md` (cara build, test, clippy, fmt, dan checklist PR) | [x] |
| 1.5 | Tambah template issue & PR di `.github/` (`bug_report`, `feature_request`, `PULL_REQUEST_TEMPLATE`) | [x] |
| 1.6 | Tambah bagian "Tangkapan Layar" di README + panduan pengambilan screenshot di `docs/screenshots/README.md` | [x] |
| 1.7 | Tambah badge CI di README (mengacu ke workflow yang sudah ada) | [x] |
| 1.8 | Tambah header lisensi/SPDX per berkas sumber (khususnya `loom-app` GPL-3.0) — *belum*, menunggu keputusan format header | [ ] |

## Batch 2 — Kualitas Kode (butuh toolchain Rust untuk verifikasi)

> Hasil audit Batch 2 ada di [`AUDIT_BATCH2.md`](AUDIT_BATCH2.md).
> Sandbox pengerjaan tidak memiliki `cargo`, jadi item yang butuh kompilasi
> ditandai `[~]` (selesai sebagian / perlu verifikasi `cargo check`).

| # | Perbaikan | Status |
|---|-----------|--------|
| 2.1 | Pecah `crates/loom-app/src/app.rs` (5.589 baris) bertahap per tanggung jawab, misalnya: `state.rs` (model & enum), `dialogs.rs`, `watcher.rs`, `vault_ops.rs`. Satu ekstraksi per PR, tanpa ubah perilaku. **Peta baris & urutan pecah** di `AUDIT_BATCH2.md` §3. **Langkah 1 selesai:** enum `AppTheme`/`CenterState`/`InspectorTab` + helper `non_empty_trimmed`/`vault_contains` → `crates/loom-app/src/state.rs` (tanpa GTK). **Langkah 2 selesai:** `popdown_parent_popover`, `confirm_trash`, `build_lore_popover`, `build_snapshot_popover`, `build_targets_popover` → `crates/loom-app/src/popovers.rs` (app.rs 5.589 → 5.277 baris). **Langkah 3 selesai:** `InspectorControls` + `buffer_text` → `inspector_controls.rs`, `QuickSwitcherWidgets` → `quick_switcher.rs` (app.rs 5.010 baris). **Langkah 4 selesai:** enum `AppMsg` (153 baris) → `messages.rs`, di-re-export `pub use` dari `app.rs` sehingga 190 pemakaian dan 9 modul pemanggil tidak berubah (app.rs 4.860 baris). **Langkah 5 selesai:** 9 fungsi presentasi murni dari `impl App` → `text_summary.rs` (tanpa GTK), dengan 4 unit test pertama di `loom-app` (app.rs kini 4.790 baris). Berikutnya: kelompok rebuild list, lalu save/conflict (butuh akses field privat → tetap method `App` atau pecah struct `App` dulu). Perlu `cargo check`/`cargo test` lokal Berikutnya: kelompok rebuild list, lalu save/conflict (butuh akses field privat → tetap method `App` atau pecah struct `App` dulu). **Terverifikasi hijau di CI** (clippy `-D warnings`, test, smoke-launch) | [~] |
| 2.2 | Pecah modul besar di `loom-core` bila perlu: `compiler.rs` (1.590 baris), `vault.rs` (1.069 baris), `pdf_export.rs` (966 baris). **Hasil audit: tidak mendesak** — modul kohesif & ter-cover test | [x] |
| 2.3 | Tambah unit test untuk logika murni di `loom-app` (saat ini test hampir hanya di `loom-core`; GUI hanya teruji lewat smoke-launch CI) — terblokir tanpa `cargo` **Sebagian selesai**: `text_summary.rs` menambah 4 unit test logika murni di `loom-app`; sisanya tetap butuh `cargo` untuk eksplorasi | [~] |
| 2.4 | Audit `unwrap()`/`expect()` di luar kode test — **selesai**: hanya 11 titik di kode produksi, 10 di antaranya aman; 1 titik berisiko (`app.rs:1235`) **sudah diperbaiki** menjadi `let-else` defensif. Detail di `AUDIT_BATCH2.md` §1, perlu `cargo check` Detail di `AUDIT_BATCH2.md` §1. **Terverifikasi hijau di CI** | [x] |
| 2.5 | Audit dependensi — **selesai**: alasan pin `docx-rs` didokumentasikan di `Cargo.toml`; temuan baru `Cargo.lock` belum di-commit (perlu `cargo generate-lockfile`). Detail di `AUDIT_BATCH2.md` §2 Detail di `AUDIT_BATCH2.md` §2. Sisa pekerjaan = commit `Cargo.lock` (lihat 3.8) | [~] |
| 2.6 | Jalankan `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, dan `cargo test --workspace` lokal; pastikan hijau sebelum Batch 3 — terblokir tanpa `cargo`. Skrip bantu: `bash scripts/verify-batch2.sh` (jalankan di mesin dengan Rust + GTK4) **Terverifikasi via CI GitHub Actions** pada commit `b7d07c8`: clippy `-D warnings`, test workspace di Xvfb, smoke-launch GUI, validasi packaging, dan validator sample vault — semuanya hijau. Skrip lokal: `bash scripts/verify-batch2.sh` | [x] |
| 2.7 | Optimasi terukur berdasarkan `docs/PERFORMANCE.md` §4: (a) hindari `fs::read_dir` per repaint dengan meng-cache hasil `manuscript_chapters()` di `App`; (b) jangan baca/parse berkas dua kali saat buka vault (`rebuild_all` membaca ulang) atau lewati `rebuild_all` bila indeks masih valid; (c) pakai `reindex_document` untuk perubahan dari watcher alih-alih reload penuh. **Kerjakan setelah baseline dari mesin nyata ada** agar dampaknya terukur | [ ] |

## Batch 3 — Produk & Rilis

| # | Perbaikan | Status |
|---|-----------|--------|
| 3.1 | Ambil screenshot/GIF nyata dari aplikasi (lihat `docs/screenshots/README.md`) dan pasang di README | [ ] |
| 3.2 | Dogfooding: tulis naskah nyata memakai Loom, catat gesekan UX, dan ubah jadi issue terprioritasi | [ ] |
| 3.3 | Validasi output Compiler: buka hasil `.epub`/`.pdf`/`.docx` di pembaca nyata (mis. Calibre, Evince, LibreOffice) dan catat hasilnya di `CHANGELOG.md` | [ ] |
| 3.4 | Uji performa vault besar (mis. 500–1.000 berkas `.md`): waktu indexing, watcher, dan scroll editor **Alat selesai:** `crates/loom-core/examples/bench_vault_large.rs` (generator vault sintetis + benchmark headless, JSON output, smoke di CI) dan `docs/PERFORMANCE.md` (cara ukur + cara baca hasil). **Sisa:** jalankan di mesin nyata & catat baseline, plus ukur GUI (cold start, RAM, input lag) yang butuh layar | [~] |
| 3.5 | Putuskan strategi platform: tetap Linux-only (GTK4) atau mulai rencanakan Windows/macOS — dokumentasikan di PRD **Selesai:** `docs/PLATFORM_STRATEGY.md` (keputusan Linux-only hingga 1.0, kondisi nyata `loom-core` vs `loom-app`, syarat & jalur porting) + rujukan dari PRD §7 | [x] |
| 3.6 | Siapkan rilis alpha pertama: tag `v0.1.0-alpha.1`, artefak Flatpak, dan catatan rilis GitHub **Draf catatan rilis selesai:** `docs/RELEASE_NOTES_v0.1.0-alpha.1.md` (isi rilis, cara mencoba, batasan jujur termasuk PDF via `typst` di Flatpak, checklist pra-tag, perintah `gh release create`). **Sisa:** commit `Cargo.lock` (`3.8`) + screenshot (`3.1`), baru buat tag | [~] |
| 3.7 | Dogfooding otomatis: `scripts/check-sample-vault.py` memvalidasi `examples/sample-vault` (frontmatter, ULID unik, semua `[[WikiLink]]` resolvable, `manuscript_order` konsisten) dan dijalankan di CI | [x] |
| 3.8 | Commit `Cargo.lock` ke repo agar build reproduksibel dan manifest Flatpak bisa memakai `cargo build --locked` (sekarang sengaja dilepas dengan komentar di `packaging/*.yml`). Jalankan `cargo generate-lockfile` di mesin dengan Rust + GTK4 **Temuan:** feature flag `typst-pdf` kosong & tak dipakai; pemanggilan `typst` adalah probe runtime, dan binary itu tidak dibundel di Flatpak (jalur fallback yang selalu aktif) — catat jujur di catatan rilis | [ ] |

---

## Catatan pengerjaan bertahap

- **Batch 1 tidak menyentuh `.rs` sama sekali**, jadi tidak ada risiko regresi perilaku. Verifikasi: `git diff --stat` hanya menunjukkan file dokumentasi/lisensi/template.
- **Batch 2 wajib dikerjakan di mesin dengan Rust + GTK4 dev headers** (sandbox ini tidak memiliki `cargo`), satu ekstraksi per perubahan kecil agar mudah direview dan di-revert.
- **Jangan naikkan versi ke 1.0.0** sebelum Batch 3 selesai. Selama masa alpha, versi tetap `0.1.x`.
