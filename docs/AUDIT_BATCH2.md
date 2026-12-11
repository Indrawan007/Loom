# Audit Batch 2 — `unwrap`/`expect`, Dependensi, dan Peta Pecah `app.rs`

> Hasil audit statis pada 11 Desember 2026 (tanpa `cargo`, karena sandbox tidak
> memiliki toolchain Rust). Semua temuan di bawah diverifikasi dengan membaca
> kode; perbaikan kode yang butuh kompilasi ditandai **perlu `cargo check`**.

---

## 1. Audit `unwrap()` / `expect()` (item 2.4)

Metode: semua kemunculan `.unwrap()` / `.expect()` dipisahkan menjadi
**kode produksi** vs **kode test** (`#[cfg(test)]`). Hasilnya jauh lebih baik
dari dugaan awal:

### Kode produksi — hanya 11 titik

| Lokasi | Kode | Putusan |
|--------|------|---------|
| `crates/loom-app/src/app.rs:1235` | `local_view.expect("local conflict view")` | ⚠️ **Satu-satunya yang berisiko.** Secara logika aman (loop 2 panel selalu mengisi `local_view` pada iterasi pertama), tapi rapuh bila loop berubah. **Sudah diperbaiki** menjadi `let Some(local_view) = local_view else { return };` — perilaku normal tidak berubah, panic diganti return defensif. Perlu `cargo check`. |
| `crates/loom-core/src/compiler.rs:424` | `line[i..].chars().next().expect("valid utf8")` di `replace_wikilinks_in_line` | ✅ Aman. Invarian loop: `i` selalu di batas karakter (`+= 1` hanya untuk backtick ASCII, `+= ch.len_utf8()` untuk karakter normal, lompatan wikilink `content_start + rel_close + 2` juga di batas karena `[[`/`]]` ASCII), dan `i < len`, jadi `next()` selalu `Some`. Pesan error-nya saja yang kurang tepat ("valid utf8" padahal maksudnya irisan tidak kosong) — perbaikan opsional, tidak mendesak. |
| `crates/loom-core/src/pdf_export.rs` (9×: baris 851, 861, 877, 885, 891, 894, 902, 919, 960) | `write!(...).expect("vec write")` / `.expect("octal write")` | ✅ Aman & idiomatis. Target tulisnya `Vec<u8>`; `Write` untuk `Vec` hanya gagal saat kehabisan memori (yang memang abort). Tidak perlu diubah. |

### Kode test — sisanya (~150 titik)

Semua `unwrap()`/`expect()` lain berada di dalam `#[cfg(test)]` (termasuk 2
titik di `crates/loom-app/src/editor.rs:1269,1275`). Itu pola yang benar:
test boleh panic dengan pesan jelas. **Tidak ada tindakan.**

**Kesimpulan 2.4:** tidak ada jalur input pengguna yang bisa panic lewat
`unwrap`/`expect` di kode produksi. Satu-satunya perbaikan yang layak sudah
dilakukan (app.rs). Sisa pekerjaan: jalankan `cargo clippy` dengan lint
`unwrap_used`/`expect_used` (jika diinginkan) untuk mencegah regresi.

## 2. Audit dependensi (item 2.5)

| Dependensi | Versi | Status / catatan |
|------------|-------|------------------|
| `docx-rs` | `=0.4.19` (pin eksak) | ⚠️ Pin eksak tidak lazim. Alasan pin kini didokumentasikan di `Cargo.toml`. Tindakan: coba `cargo update -p docx-rs`, jalankan test ekspor DOCX, lalu longgarkan bila hijau. |
| `serde_yml` | `0.0.12` | ⚠️ Fork dari `serde_yaml` yang diarsipkan. Berfungsi, tapi risiko pemeliharaan jangka panjang. Alternatif (`serde_yaml_ng` dsb.) butuh migrasi + test frontmatter. Jangan migrasi tanpa test. |
| `epub-builder` | `0.7` | ✅ Wajar. |
| `rusqlite` | `0.32` + `bundled` | ✅ Bagus — SQLite ter-bundel, tidak butuh lib sistem. |
| `pulldown-cmark` | `0.12` | ✅ Wajar. |
| `notify` | `7.0` | ✅ Wajar. |
| `ulid`, `toml`, `thiserror`, `chrono`, `fs2`, `tempfile` | — | ✅ Wajar. |
| `relm4` | `0.9.1` (+ `gnome_45`) | ⚠️ API Relm4 masih bergerak cepat antar 0.9.x; upgrade bisa breaking. Naikkan hanya dengan test GUI (Xvfb) hijau. |
| `sourceview5` | `0.9` | ⚠️ Sama seperti Relm4 — pasangan versi dengan Relm4, upgrade bersamaan. |
| `Cargo.lock` | **tidak ada di repo** | ⚠️ Temuan baru: workspace berisi biner (`loom-app`) sebaiknya meng-commit `Cargo.lock` agar build reproduksibel. `.gitignore` tidak mengabaikannya — lock memang belum pernah di-generate/di-commit. Tindakan: `cargo generate-lockfile` (atau build pertama) lalu commit hasilnya. **Tidak bisa dilakukan di sandbox ini (tanpa cargo).** |

## 3. Peta `crates/loom-app/src/app.rs` (5.589 baris) & rencana pecah (item 2.1)

| Baris | Isi | Ukuran |
|-------|-----|--------|
| 1–31 | Import | — |
| 32–56 | Enum `AppTheme`, `CenterState`, `InspectorTab` | ~25 baris |
| 57–210 | Enum `AppMsg` (74 varian) | ~154 baris |
| 211–335 | `InspectorControls` + impl | ~125 baris |
| 336–473 | `QuickSwitcherWidgets` + impl | ~138 baris |
| 474–488 | Helper `buffer_text`, `non_empty_trimmed` | ~15 baris |
| 489–559 | Struct `App` | ~71 baris |
| 560–1506 | `impl App` (logika bisnis: vault, save, conflict, rebuild list) | ~947 baris |
| 1507–1785 | Builder popover bebas (`confirm_trash`, `build_lore_popover`, `build_snapshot_popover`, `build_targets_popover`) | ~279 baris |
| 1791–3860 | **`view!` macro** (seluruh tata letak jendela) | **~2.070 baris** |
| 3861–4194 | `init()` | ~334 baris |
| 4195–5586 | **`update()`** (74 varian `AppMsg`) | **~1.392 baris** |
| 5587–5590 | Helper `vault_contains` | ~4 baris |

### Urutan pecah yang disarankan (satu langkah per PR, tanpa ubah perilaku)

1. **Paling aman:** pindahkan enum + helper murni ke `state.rs`
   (`AppTheme`, `CenterState`, `InspectorTab`, `buffer_text`,
   `non_empty_trimmed`, `vault_contains`). Tidak menyentuh GTK.
2. **Aman:** pindahkan builder popover ke `popovers.rs`
   (baris 1507–1785) — fungsi bebas, dependensinya jelas.
3. **Sedang:** pindahkan `InspectorControls` dan `QuickSwitcherWidgets`
   ke modulnya masing-masing.
4. **Hati-hati:** pecah `impl App` (560–1506) per kelompok
   (vault/save/conflict vs rebuild list vs dialog).
5. **Paling sulit, terakhir:** `view!` dan `update()` — hanya bisa dipecah
   dengan mengekstrak sub-komponen Relm4 baru (mis. `topbar.rs`,
   `inspector.rs`, `center.rs`), bukan sekadar pindah baris. Butuh test GUI
   Xvfb di setiap langkah.

Modul besar di `loom-core` (`compiler.rs` 1.590, `vault.rs` 1.069,
`pdf_export.rs` 966 baris) **tidak mendesak** dipecah: mereka kohesif per
tanggung jawab dan ter-cover test. Pecah hanya bila ada kebutuhan nyata.

## 4. Yang masih terblokir tanpa `cargo` (item 2.3, 2.6)

- Menulis unit test baru untuk `loom-app` dan menjalankan
  `cargo fmt` / `cargo clippy -D warnings` / `cargo test --workspace`
  **tidak dapat diverifikasi di sandbox ini**. Perubahan `.rs` pada batch ini
  dibatasi pada satu baris `let-else` di atas yang diverifikasi manual.
- Langkah berikutnya di mesin dengan Rust + GTK4 dev headers:
  `cargo check`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace`, lalu commit `Cargo.lock`.
