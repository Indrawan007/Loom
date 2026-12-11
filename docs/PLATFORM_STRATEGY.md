# Strategi Platform — Loom

> Keputusan resmi mengenai platform target: apa yang **didukung sekarang**,
> apa yang **sengaja belum**, dan syarat apa yang harus dipenuhi sebelum
> menambah platform baru. Dokumen ini menjawab item rencana `3.5` di
> `docs/IMPROVEMENT_PLAN.md` dan melengkapi PRD §7 (Non-Functional) dan §9
> (Out of Scope).

**Status keputusan:** Linux-first, satu platform, sampai 1.0.
**Tanggal:** 11 Desember 2026 · **Versi aplikasi:** 0.1.0 (Alpha)

---

## 1. Keputusan

**Loom adalah aplikasi Linux dan akan tetap Linux-only hingga rilis 1.0.**

Alasannya bukan karena porting mustahil, tetapi karena menyelesaikan satu
platform dengan benar lebih bernilai daripada setengah jadi di tiga platform.
Loom bersaing dengan Scrivener/Obsidian/Ulysses; keunggulannya adalah menjadi
*warga kelas satu* di desktop Linux — bukan menjadi aplikasi lintas platform
yang medioker.

Konsekuensi yang diterima secara sadar:

- Tidak ada build resmi untuk Windows, macOS, Android, atau iOS.
- Tidak ada dukungan komunitas resmi untuk platform tersebut; *fork* tetap
  diperbolehkan oleh lisensi (GPL-3.0) tetapi tidak akan dijawab di issue
  tracker.
- Semua pekerjaan UI boleh memakai API GTK4/Libadwaita tanpa lapisan abstraksi
  lintas platform. Tidak ada "portability tax" selama fase ini.

---

## 2. Kondisi nyata hari ini (fakta, bukan aspirasi)

| Lapisan | Kondisi | Portabilitas |
| :--- | :--- | :--- |
| `loom-core` (engine) | 19 modul, **0 referensi GTK/GDK/GLib** — murni Rust | **Portabel apa adanya**: parsing Markdown, frontmatter, SQLite index, snapshot, watcher, compiler EPUB/DOCX/PDF |
| `loom-app` (GUI) | ~1.134 referensi ke `gtk::`/`adw::`/`relm4::`/`sourceview5` | **Terikat GTK4**: `app.rs` (tumpukan `view!`/`update!`), `editor.rs`, seluruh widget |
| Distribusi | Flatpak (manifest siap), `.desktop`, AppStream MetaInfo, ikon SVG | **Linux-only** |
| PDF export | Biner `typst` di-probe saat runtime (`Command::new("typst")`); bila tidak ada → **fallback PDF 1.7 murni Rust** | Portabel, tapi pada Flatpak `typst` tidak dibundel → jalur fallback yang selalu dipakai |
| CI | Ubuntu 24.04, GTK4 + Libadwaita + GtkSourceView 5, Xvfb | Linux-only |

**Pemisahan ini adalah aset utama.** Karena `loom-core` tidak mengenal GTK,
menambah platform baru pada dasarnya berarti **menulis ulang lapisan UI**, bukan
memindahkan seluruh aplikasi. Nilai jangka panjang proyek ini ada pada
`loom-core`, dan itu sudah dijaga.

---

## 3. Konsekuensi teknis yang perlu diingat

1. **`typst` tidak dibundel di Flatpak.** Manifest `packaging/*.yml` tidak
   memuat modul Typst, jadi pengguna Flatpak selalu mendapat PDF jalur fallback
   (murni Rust, PDF 1.7). Ini bukan bug, tetapi harus dikatakan jujur di
   dokumentasi rilis: *kualitas tipografi cetak terbaik membutuhkan `typst` di
   `PATH`, dan jalur itu tersedia untuk build non-Flatpak.*
2. **Feature flag `typst-pdf` sudah dihapus.** Flag itu kosong (`typst-pdf = []`)
   dan tidak dirujuk kode mana pun; pemanggilan `typst` memang probe runtime
   (`Command::new("typst")`). Flag kosong hanya menimbulkan kesan bahwa PDF
   "butuh fitur khusus", jadi diganti komentar penjelas di
   `crates/loom-core/Cargo.toml` dan tabel PRD §3.2 sudah diluruskan. Bila kelak
   `typst` dipakai sebagai *library*, barulah feature flag yang menggerbang
   dependensi itu diperlukan.
3. **Tidak ada komponen UI yang boleh bergantung pada `loom-core` untuk hal
   yang berbau Linux.** Sebaliknya, setiap logika bisnis baru yang bisa diuji
   tanpa layar **wajib** ditaruh di `loom-core` atau modul GTK-free di
   `loom-app` (pola `state.rs`, `text_summary.rs`, `messages.rs`). Aturan ini
   sudah membuahkan test pertama yang bisa jalan tanpa Xvfb.

---

## 4. Syarat sebelum platform kedua dipertimbangkan

Porting **tidak** akan dimulai sebelum semua syarat berikut terpenuhi:

1. Rilis 1.0 Linux stabil dan terpasang di Flathub.
2. Seluruh fitur PRD §4 selesai dan diuji end-to-end (compiler tervalidasi di
   Calibre/Evince/LibreOffice).
3. `loom-app/src/app.rs` sudah terpecah menjadi sub-komponen Relm4 (sisa
   pekerjaan rencana `2.1`); mem-porting satu berkas 4.700 baris tanpa batas
   tanggung jawab yang jelas adalah proyek yang tidak dapat dikelola.
4. Ada kontributor yang berkomitmen memelihara platform tersebut jangka
   panjang. Porting tanpa pemelihara akan membusuk dan merusak reputasi proyek.

---

## 5. Jalur teknis bila kelak dilakukan

Hanya bila keempat syarat di §4 terpenuhi. Urutan berdasarkan biaya:

| Opsi | Biaya | Catatan |
| :--- | :--- | :--- |
| **A. Windows (GTK4 native)** | Menengah | GTK4 punya backend Windows. `loom-core` dipakai apa adanya. Hambatan nyata: IME, font rendering, *file watcher* (`notify`) per-platform, dan pengemasan (MSIX/installer). |
| **B. macOS (GTK4 native)** | Menengah–tinggi | GTK4 di macOS berjalan tetapi terasa *non-native* (menu bar, keyboard shortcut, aksesibilitas). Kebanyakan pengguna macOS mengharapkan tampilan AppKit. |
| **C. Web (mis. Tauri/egui + `loom-core` → WASM)** | Tinggi | SQLite (`rusqlite`) dan `notify` tidak portabel ke WASM; perlu backend terpisah atau indeks in-memory. Hanya masuk akal bila fitur inti di `loom-core` benar-benar dipisah dari I/O. |
| **D. Pembaca mobile** (read-only) | Menengah | Skenario paling realistis pasca-1.0: aplikasi **baca** naskah di tablet, tanpa editor. Memanfaatkan compiler Markdown + SQLite yang sudah ada. |

**Rekomendasi bila harus memilih satu:** opsi **D** dulu (nilai tinggi, risiko
rendah, tidak menyentuh editor), baru **A**.

---

## 6. Yang tidak akan pernah dilakukan

- Menjanjikan platform tanpa build resmi & tanpa pemelihara.
- Menambahkan lapisan abstraksi UI "supaya gampang di-porting nanti" sebelum
  porting benar-benar dimulai. Itu biaya hari ini untuk manfaat spekulatif.
- Menjual dukungan Windows/macOS sebagai fitur sebelum ada.

---

## 7. Ringkasan untuk pengguna

> Loom dibuat untuk Linux. Bila kamu memakai Windows atau macOS, kamu bisa
> membaca dan mengedit vault Loom-mu dengan editor teks apa pun — vault-nya
> Markdown biasa beserta `.loom/project.toml` — tetapi aplikasi Loom sendiri
> belum tersedia di sana, dan belum ada tanggal untuk itu.
