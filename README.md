# Loom

**Loom** adalah studio penulisan novel & *worldbuilding* berbasis Markdown (*local-first*) yang dirancang secara *native* untuk desktop Linux menggunakan **Rust**, **GTK4**, **Libadwaita**, **Relm4**, dan **GtkSourceView 5**.

Loom memadukan manajemen struktur naskah ala *Scrivener* (**The Binder**, Bab & Adegan, *Scrivenings*, **Corkboard**, *Snapshots*, **The Compiler** ke EPUB/PDF/DOCX/MD) dengan manajemen dunia cerita berjejaring ala *Obsidian* (`[[WikiLinks]]`, *Hover Preview*, *Backlinks*, `#tags`, *Split View*, dan *Hybrid Live-Preview*).

---

## Status Peta Jalan V1.0 — Seluruh Fase (Fase 1–4) Selesai

### 1. Manajemen Proyek, Binder, & Indeks SQLite (`loom-core` + `loom-app`)
- **Local-First Vault:** Proyek hanyalah folder biasa berisi berkas `.md` murni (ramah Git, Syncthing, dan backup cloud).
- **Pemisahan Manuscript & Worldbuilding:** Mengelola bab/adegan naskah terpisah dari ensiklopedia Karakter, Lokasi, dan Lore (penghitung kata novel tidak mencampur kata dari folder *Worldbuilding*).
- **Custom Ordering Berbasis `ULID`:** Urutan adegan di `.loom/project.toml` mendukung *Drag-and-Drop* serta tombol `↑`/`↓` dan tahan terhadap penggantian nama berkas di luar aplikasi.
- **SQLite Graph & Search Cache (`.loom/index.db`):** Pengindeksan relasional cepat (`rusqlite` *bundled*) untuk `[[WikiLinks]]`, alias, `#tags`, dan *Backlinks*.
- **Background File Watcher (`notify`):** Memantau perubahan berkas `.md` dari luar aplikasi secara *real-time*.
- **Soft-Delete `.loom/trash/`:** Adegan yang dihapus dipindahkan ke `.loom/trash/` lengkap dengan manifest untuk pemulihan (*Restore*) satu klik.

### 2. Editor Fiksi, Tipografi Kustom, & Hybrid Live-Preview (`GtkSourceView 5`)
- **Hybrid Live-Preview (`Ctrl+M`):** Merender *Heading*, **Bold**, *Italic*, ~~Strikethrough~~, `Inline Code`, Blockquote, `[[WikiLinks]]`, dan `#tags` sembari menyembunyikan markah sintaks Markdown—kecuali pada baris tempat kursor aktif berada.
- **Kustomisasi Tipografi Editor:** Pilih jenis huruf (**Serif Sastra**, **Sans-Serif Modern**, atau **Monospace**), ukuran huruf (`11pt`–`26pt`), lebar kolom teks (*Sempit*, *Ideal*, *Lebar*), dan spasi antarbaris (*Rapat*, *Nyaman*, *Lega*) yang tersimpan otomatis di `.loom/project.toml`.
- **Focus Mode (`Ctrl+Shift+F`) & Typewriter Scrolling (`Ctrl+Shift+T`):** Meredupkan paragraf selain paragraf aktif dan mengunci baris ketik di tengah vertikal layar.
- **Smart Typography:** Konversi otomatis `--` → `—`, `...` → `…`, dan tanda petik lurus menjadi *curly quotes* (`“...”` / `‘...’`).
- **Continuous Mode (*Scrivenings*):** Klik judul Bab (`📖`) di Binder untuk membaca & menyunting seluruh adegan dalam satu bab secara menyambung dengan *Undo/Redo* terisolasi per berkas.
- **Split View (`Ctrl+Shift+\`):** Buka editor referensi di sisi kanan untuk menyandingkan naskah adegan dengan lembar profil Karakter atau Lokasi.

### 3. Sistem Worldbuilding & `[[WikiLinks]]`
- **Autocomplete `[[` & Dukungan Alias:** Ketik `[[` untuk mencari cepat catatan Karakter, Lokasi, Lore, atau Adegan; mendukung alias alami `[[Arya Wijaya|Arya]]`.
- **Hover Preview & Navigasi Klik:** Arahkan tetikus ke atas `[[WikiLink]]` untuk mengintip ringkasan dan atribut YAML tanpa berpindah berkas (`Ctrl+Klik` untuk membuka, `Ctrl+Shift+Klik` untuk membuka di *Split View*).
- **Tabel Properti YAML Frontmatter Interaktif:** Merender atribut kustom (`peran`, `usia`, `asal`, `lokasi`, `cuaca`) sebagai tabel properti rapi di bagian atas editor.
- **Backlinks & Quick Switcher (`Ctrl+K` / `Ctrl+P`):** Daftar *mention context* di Inspektur Kanan serta pencarian kilat lintas judul dan `#tag`.

### 4. Corkboard View, The Compiler (EPUB / PDF / DOCX / MD / Typst), & Lokalisasi
- **Corkboard View (`Ctrl+Shift+C`):** Papan kartu indeks interaktif (`GtkFlowBox`) yang menampilkan nomor adegan, bab, indikator warna status draf, POV, jumlah kata, serta **sinopsis yang dapat diedit langsung pada kartu**. Mendukung **Drag-and-Drop antar kartu** untuk merombak alur cerita secara visual!
- **The Compiler (`Ctrl+Shift+E`):** Mesin kompilasi buku pintar yang menggabungkan seluruh naskah sesuai urutan Binder, membersihkan `[[WikiLinks]]` menjadi teks biasa/alias, menghapus `#tag` kerja, mengecualikan catatan revisi pribadi (`notes`), serta menyisipkan halaman judul otomatis, daftar isi (*Table of Contents*), penomoran bab, dan ornamen pemisah adegan (*dinkus*):
  - **`.epub`** — eBook standar EPUB 3.0 dengan lembar gaya tipografi buku (`epub-builder`).
  - **`.pdf`** — Buku siap cetak melalui tata letak **Typst** (otomatis memakai `typst compile` bila terpasang, dengan *fallback* mesin PDF 1.7 murni Rust bawaan sehingga bekerja instan tanpa dependensi eksternal!).
  - **`.docx`** — Dokumen Microsoft Word / LibreOffice Writer (`docx-rs`) lengkap dengan *header*, nomor halaman, dan preset *Standard Manuscript Format* (Courier 12pt spasi ganda) maupun *Trade Paperback* / *Novel A5*.
  - **`.md` & `.typ`** — Ekspor naskah Markdown tunggal bersih atau kode sumber tata letak cetak Typst.
- **Lokalisasi Dwibahasa & Pengemasan Rilis Linux:** Mendukung pergantian bahasa antarmuka (**Bahasa Indonesia** & **English**) serta dilengkapi manifest **Flatpak**, `.desktop`, AppStream MetaInfo XML, dan ikon SVG di direktori `packaging/`.

---

## Struktur Workspace

```text
Loom/
├── Cargo.toml                  # Definisi Cargo Workspace
├── docs/
│   └── PRD.md                  # Product Requirements Document (v1.1)
├── crates/
│   ├── loom-core/              # Engine murni Rust (Vault, SQLite Index, Watcher, WikiLinks, Live-Preview, Compiler EPUB/PDF/DOCX/MD/Typst)
│   └── loom-app/               # Aplikasi desktop GTK4 + Libadwaita + Relm4 + GtkSourceView 5 (Binder, Editor, Scrivenings, Corkboard, Compiler UI)
├── examples/
│   └── sample-vault/           # Contoh proyek novel siap buka ("Lautan Kabut Utara")
└── packaging/                  # Manifest Flatpak, berkas .desktop, AppStream MetaInfo, & ikon SVG
```

## Prasyarat Sistem (Linux)

Pastikan paket *development headers* untuk **GTK4**, **Libadwaita**, dan **GtkSourceView 5** sudah terpasang di distribusi Linux kamu (SQLite, ZIP/EPUB, DOCX, dan PDF sudah dibundel murni di Cargo):

- **Ubuntu 24.04+ / Debian 13+ / Pop!_OS / Linux Mint:**
  ```bash
  sudo apt install build-essential pkg-config libgtk-4-dev libadwaita-1-dev libgtksourceview-5-dev
  ```
- **Fedora:**
  ```bash
  sudo dnf install gcc pkgconf-pkg-config gtk4-devel libadwaita-devel gtksourceview5-devel
  ```
- **Arch Linux / EndeavourOS / Manjaro:**
  ```bash
  sudo pacman -S base-devel pkgconf gtk4 libadwaita gtksourceview5
  ```
*(Opsional: pasang paket `typst` jika ingin kompilasi PDF menggunakan mesin sistem Typst secara langsung).*

## Instalasi di Arch Linux

Repository menyediakan paket pengembangan `loom-novel-git` untuk Arch Linux dan turunannya. Paket ini membangun kode dari branch **main** upstream (bukan perubahan lokal yang belum di-merge); paket ini belum dipublikasikan di AUR. Diperlukan koneksi internet untuk mengambil source dan dependensi Rust.

```bash
sudo pacman -S --needed base-devel git
git clone https://github.com/Indrawan007/Loom.git
cd Loom/packaging/arch
makepkg -si
```

Jalankan `loom` dari terminal atau buka **Loom** dari menu aplikasi. Untuk memperbarui, jalankan kembali `makepkg -si` dari direktori tersebut. Untuk menghapusnya, gunakan `sudo pacman -R loom-novel-git`. Paket opsional `typst` memungkinkan ekspor PDF yang mendukung lebih banyak karakter Unicode.

## Menjalankan, Menguji, & Membangun Paket Flatpak

1. **Jalankan seluruh *unit & integration test* pada `loom-core` (termasuk pengujian ekspor EPUB, PDF, DOCX, MD, & Typst):**
   ```bash
   cargo test -p loom-core
   ```
2. **Jalankan aplikasi Loom langsung dengan contoh novel (*Sample Vault*):**
   ```bash
   cargo run -p loom-app -- examples/sample-vault
   ```
3. **Membangun paket Flatpak secara lokal (opsional):**
   ```bash
   flatpak-builder --user --install --force-clean build-flatpak packaging/io.github.indrawan007.Loom.yml
   ```

## Pintasan Keyboard Lengkap

### Pemformatan Teks & Struktur Prosa (Reversibel / Toggle)

| Pintasan | Fungsi |
| :--- | :--- |
| `Ctrl + B` | Toggle **Bold / Tebal** (`**teks**`) |
| `Ctrl + I` | Toggle *Italic / Miring* (`*teks*`) |
| `Ctrl + U` | Toggle <u>Underline / Garis Bawah</u> (`<u>teks</u>`) |
| `Ctrl + Shift + X` | Toggle ~~Strikethrough / Coret~~ (`~~teks~~`) |
| `Ctrl + E` / `` Ctrl + ` `` | Toggle `Inline Code / Monospace` (`` `teks` ``) |
| `Ctrl + L` | Bungkus kata/seleksi menjadi tautan **`[[WikiLink]]`** |
| `Ctrl + 1` / `2` / `3` | Toggle **Heading 1 / 2 / 3** (`# `, `## `, `### `) |
| `Ctrl + 0` | Kembalikan baris ke **Paragraf Normal** |
| `Ctrl + Shift + Q` / `Ctrl + >` | Toggle **Blockquote / Kutipan** (`> `) |
| `Ctrl + Shift + 8` | Toggle **Bullet List** (`- `) |
| `Ctrl + Shift + 7` | Toggle **Numbered List** (`1. `) |
| `Ctrl + Shift + -` | Sisipkan **Pemisah Adegan (*Scene Break*)** (`*  *  *`) |

### Reader Mode

Use **Ctrl+Shift+R** or **Appearance → Writing Modes → Reader Mode** to read the current scene, chapter (Scrivenings), or split reference without editing text. Reader Mode renders Markdown and disables editor formatting and metadata edits; press the shortcut again to return to editing. This is an editor safeguard, not a vault-wide lock: file operations such as Trash and snapshot restore remain available.

### Navigasi, Tampilan, & Proyek

| Pintasan | Fungsi |
| :--- | :--- |
| `Ctrl + Klik` (pada `[[WikiLink]]`) | Buka catatan tujuan (atau **otomatis buat catatan baru** jika belum ada) |
| `Ctrl + Shift + Klik` (pada `[[WikiLink]]`) | Buka / buat catatan tujuan langsung di panel **Split View** kanan |
| `Ctrl + Shift + C` | Toggle **Corkboard View** (papan kartu adegan interaktif dengan *Drag-and-Drop*) |
| `Ctrl + Shift + E` | Buka **The Compiler** (ekspor buku ke `.epub`, `.pdf`, `.docx`, `.md`, atau `.typ`) |
| `Ctrl + K` / `Ctrl + P` | Buka **Quick Switcher** (lompat cepat ke adegan, karakter, lokasi, atau `#tag`) |
| `Ctrl + Shift + R` | Toggle **Reader Mode** (read-only editor) |
| `Ctrl + M` | Toggle **Hybrid Live-Preview** / *Source Mode* |
| `Ctrl + Shift + \` | Toggle **Split View** (editor referensi berdampingan di sisi kanan) |
| `Ctrl + O` | Buka folder *Vault* lokal |
| `Ctrl + S` | Simpan seluruh perubahan sekarang secara atomik (*auto-save* aktif otomatis setelah 2 detik) |
| `Ctrl + Shift + S` | Ambil *Snapshot* lokal dari berkas aktif |
| `Ctrl + Shift + D` / `F11` | *Pure Zen Mode* (sembunyikan TopBar, kedua sidebar, properti & floating bar — tekan `Esc` untuk keluar) |
| `Ctrl + Shift + F` | Toggle *Focus Mode* (redupkan paragraf selain yang aktif) |
| `Ctrl + Shift + T` | Toggle *Typewriter Scrolling* (kunci baris ketik di tengah layar) |
| `Ctrl + \` | Tampilkan/sembunyikan panel kiri (*The Binder*) |
| `Ctrl + Alt + I` | Tampilkan/sembunyikan panel kanan (*Inspektur*) |

## Dokumentasi

- [**Product Requirements Document (PRD)**](docs/PRD.md)

## Lisensi

- **`loom-core`**: MIT License
- **`loom-app` (GUI)**: GPL-3.0-or-later

Indikator penyimpanan pada floating bar: titik hijau berarti tersimpan; oranye berarti ada perubahan yang belum tersimpan. Arahkan kursor ke titik untuk melihat keterangannya.
