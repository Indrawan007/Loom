# Catatan Rilis — Loom v0.1.0-alpha.1

> **Draf.** Dokumen ini disiapkan untuk item rencana `3.6`. Jangan membuat tag
> sebelum dua hal beres: **`Cargo.lock` di-commit** (item `3.8`) dan
> **screenshot asli** ada (item `3.1`). Rilis tanpa kedua hal itu akan
> memberi kesan proyek lebih matang daripada kenyataannya.
>
> Cara memakai: salin isi bagian **Catatan Rilis** ke GitHub Release untuk tag
> `v0.1.0-alpha.1` (target commit: HEAD `main` setelah PR digabung).

---

## Metadata rilis

| Atribut | Nilai |
| :--- | :--- |
| Tag | `v0.1.0-alpha.1` |
| Versi Cargo | `0.1.0` (workspace, `Cargo.toml:9`) |
| Jenis | Pre-release — **alpha**, bukan siap produksi |
| Platform | Linux (Wayland / X11) — lihat [`PLATFORM_STRATEGY.md`](PLATFORM_STRATEGY.md) |
| Runtime Flatpak | `org.gnome.Platform` 47 + `org.freedesktop.Sdk.Extension.rust-stable` |
| Rust minimum | 1.80 (`rust-version`), edition 2021 |
| Lisensi | `loom-core` MIT · `loom-app` GPL-3.0-or-later |

### Checklist sebelum tag

- [ ] `Cargo.lock` di-commit (item `3.8`) — tanpa ini `cargo build --locked` dan
      build Flatpak reprodusibel tidak mungkin.
- [ ] Tiga langkah CI hijau di `main` setelah PR digabung.
- [ ] Screenshot asli terpasang (item `3.1`), minimal: editor, Binder, Corkboard.
- [ ] `scripts/check-sample-vault.py` lolos.
- [ ] Tag `v0.1.0-alpha.1` dibuat dari `main`, ditandai **"Set as a pre-release"**.
- [ ] Perintah di bagian "Cara Mencoba" dijalankan apa adanya di mesin bersih.

---

## Catatan Rilis

### Loom v0.1.0-alpha.1

**Rilis alpha pertama.** Loom adalah studio penulisan novel & *worldbuilding*
berbasis Markdown yang *local-first* dan *native* Linux (Rust + GTK4 +
Libadwaita + Relm4 + GtkSourceView 5).

Ini **alpha**: fitur intinya sudah berjalan dan dipakai untuk mengerjakan naskah
nyata, tetapi belum ada jaminan stabilitas API, format, atau migrasi data.
**Cadangkan vault-mu** (cukup `git init` atau salin foldernya) sebelum dipakai
untuk naskah yang sedang dikerjakan.

#### Yang bisa dilakukan

- **Vault = folder biasa berisi `.md`.** Tanpa database tersembunyi sebagai
  sumber kebenaran; `index.db` hanyalah cache yang bisa dibangun ulang, ramah
  Git/Syncthing/Nextcloud.
- **Struktur naskah ala Scrivener.** The Binder dengan urutan adegan berbasis
  ULID yang tahan rename, pemisahan *Manuscript* dan *Worldbuilding*, soft-delete
  ke `.loom/trash/`, dan snapshot lokal.
- **Editor fiksi.** Hybrid Live-Preview, Focus Mode, Typewriter Scrolling, Smart
  Typography, Scrivenings (sunting satu bab menyambung), Split View, Corkboard.
- **Worldbuilding berjejaring.** `[[WikiLinks]]` + alias, autocomplete `[[`,
  hover preview, backlinks, `#tags`, dan tabel properti YAML frontmatter.
- **The Compiler.** Ekspor ke **Epub, PDF, DOCX, Markdown, dan sumber Typst**.
- **Dua bahasa antarmuka:** Indonesia (default) dan Inggris.
- **Tipografi yang tersimpan:** keluarga huruf, ukuran 11–26 pt, lebar kolom,
  dan spasi antarbaris disimpan di `.loom/project.toml`.

#### Cara mencoba

Prasyarat (Debian/Ubuntu):

```bash
sudo apt install build-essential pkg-config \
    libgtk-4-dev libadwaita-1-dev libgtksourceview-5-dev
```

Fedora / Arch: lihat [`CONTRIBUTING.md`](../CONTRIBUTING.md).

```bash
git clone https://github.com/Indrawan007/Loom
cd Loom
cargo run -p loom-app -- examples/sample-vault
```

Contoh vault berisi proyek novel "Lautan Kabut Utara" supaya semua fitur
langsung terlihat tanpa perlu menyiapkan naskah.

Flatpak (opsional, butuh `flatpak-builder`):

```bash
flatpak-builder --user --install --force-clean build-flatpak \
    packaging/io.github.indrawan007.Loom.yml
```

#### Yang perlu diketahui (batasan jujur)

- **Alpha.** Simpan pekerjaanmu di Git atau salinan berkala. Fitur bisa berubah
  tanpa jalur migrasi.
- **Linux saja.** Tidak ada build Windows/macOS/mobile. Vault tetap bisa dibaca
  di sistem apa pun karena Markdown biasa — lihat
  [`PLATFORM_STRATEGY.md`](PLATFORM_STRATEGY.md).
- **PDF di Flatpak memakai jalur fallback.** Ekspor PDF mencoba biner `typst`
  di `PATH` lebih dulu; bila tidak ada, Loom memakai penulis PDF 1.7 murni Rust
  sehingga ekspor **selalu berhasil**, tetapi tipografi cetaknya lebih sederhana.
  Biner `typst` tidak dibundel di Flatpak, jadi pengguna Flatpak selalu memakai
  jalur fallback. Untuk kualitas cetak terbaik, jalankan build non-Flatpak
  dengan `typst` terpasang.
- **Build reprodusibel belum dijamin** selama `Cargo.lock` belum di-commit
  (item `3.8`).
- **Dependensi yang perlu perhatian saat upgrade:** `relm4 0.9`, `sourceview5 0.9`,
  dan pin eksak `docx-rs = "=0.4.19"` (alasannya ada di komentar `Cargo.toml`).
- **Belum ada telemetri atau jaringan apa pun.** Loom tidak mengirim data ke mana
  pun; tidak ada akun, tidak ada sinkronisasi awan.
- **Performa belum dipublikasikan sebagai baseline.** Alat ukurnya sudah ada
  (`cargo run --release -p loom-core --example bench_vault_large`); hasil dari
  mesin nyata akan dicatat di [`PERFORMANCE.md`](PERFORMANCE.md).

#### Diuji bagaimana

Setiap push dijalankan lewat GitHub Actions pada Ubuntu 24.04 dengan GTK4 asli:

- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test --workspace --all-targets` di bawah Xvfb (41 unit test: 34 di
  `loom-core`, 7 di `loom-app`)
- smoke-launch GUI sungguhan membuka `examples/sample-vault` selama 4 detik
- validasi `desktop-file-validate` + `appstreamcli validate`
- validator sample vault (frontmatter, ULID unik, semua `[[WikiLink]]`
  *resolvable*, `manuscript_order` konsisten)
- smoke benchmark vault sintetis

#### Masalah yang sudah diketahui

Lihat issue berlabel `known-issue`. Yang sudah tercatat di repo:

- Indeks SQLite dibangun ulang setiap kali vault dibuka dan tiap berkas dibaca
  dua kali (`docs/PERFORMANCE.md` §4).
- Baris statistik UI memicu `fs::read_dir` pada setiap repaint, termasuk saat
  mengetik (`docs/PERFORMANCE.md` §4, rencana `2.7`).
- Screenshot resmi belum tersedia (rencana `3.1`).

#### Ucapan terima kasih

Dibangun di atas Rust, GTK4, Libadwaita, Relm4, GtkSourceView 5, `pulldown-cmark`,
`rusqlite`, `notify`, `epub-builder`, `docx-rs`, dan `ulid`.

**Umpan balik paling berguna saat alpha:** laporan vault yang gagal dibuka,
naskah yang salah tersimpan, dan ekspor yang tidak terbaca di pembaca EPUB/PDF
nyata.

---

## Lampiran: teks untuk `git tag`

```bash
# Setelah checklist selesai dan PR digabung ke main:
git switch main && git pull
git tag -a v0.1.0-alpha.1 -m "Loom v0.1.0-alpha.1 — rilis alpha pertama"
git push origin v0.1.0-alpha.1
gh release create v0.1.0-alpha.1 \
    --title "Loom v0.1.0-alpha.1" \
    --prerelease \
    --notes-file docs/RELEASE_NOTES_v0.1.0-alpha.1.md
```

Catatan: berkas ini memuat header "Draf" dan checklist internal, jadi untuk
GitHub Release salin hanya bagian **Catatan Rilis** ke `--notes-file`, atau
pindahkan checklist ke issue terpisah lebih dulu.
