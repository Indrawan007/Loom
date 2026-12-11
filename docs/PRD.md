# Product Requirements Document (PRD) — Loom

| Atribut | Detail |
| :--- | :--- |
| **Nama Proyek** | **Loom** *(Kode Nama)* |
| **Versi Dokumen** | 1.2 |
| **Tanggal Pembaruan** | 11 Desember 2026 |
| **Platform Target** | Linux (Native Desktop — Wayland / X11). **Linux-only hingga 1.0** — lihat [`PLATFORM_STRATEGY.md`](PLATFORM_STRATEGY.md) |
| **Bahasa Pemrograman** | Rust |
| **Arsitektur Paket** | Cargo Workspace (`loom-core` & `loom-app`) |
| **Lisensi Target** | Open Source (`GPL-3.0-or-later` untuk aplikasi GUI, `MIT` untuk `loom-core`) |

---

## 1. Ringkasan Eksekutif (Overview)

**Loom** adalah aplikasi editor teks berbasis Markdown yang dirancang khusus untuk penulis novel dan fiksi panjang di ekosistem Linux. Aplikasi ini menggabungkan dua filosofi utama:

1. **Manajemen struktur naskah ala *Scrivener*:** Pengelolaan Bab (*Chapter*), Adegan (*Scene*), Papan Kartu (*Corkboard*), Status Draf, dan tampilan *Scrivenings* (penggabungan adegan berurutan).
2. **Manajemen pengetahuan berjejaring ala *Obsidian*:** Tautan dua arah (`[[WikiLinks]]`), *Backlinks*, *Hover Preview*, serta pendekatan *local-first* berbasis berkas teks biasa (*plain-text Markdown*) untuk membangun dunia cerita (*worldbuilding*).

---

## 2. Pernyataan Masalah (Problem Statement)

1. **Keterbatasan Alat *PKM* (seperti *Obsidian*):** Sangat kuat untuk mencatat *lore*, karakter, dan ensiklopedia dunia cerita, tetapi tidak dirancang untuk menyusun naskah panjang yang berurutan (sulit mengatur ulang urutan adegan lintas bab, melihat naskah secara menyambung, serta mengompilasi naskah menjadi buku siap cetak/eBook).
2. **Ketiadaan *Scrivener* Native di Linux:** Penulis Linux terpaksa menggunakan Wine yang sering terkendala kompatibilitas *font rendering*, *scaling* HiDPI/Wayland, serta format berkas tertutup yang menyulitkan *version control* (`git`).
3. **Keterbatasan Alternatif Linux Saat Ini:** Aplikasi seperti *Manuskript* atau *NovelWriter* umumnya berbasis Python/Qt dengan antarmuka yang terasa kurang terintegrasi di desktop modern atau belum memiliki sistem *bidirectional linking* dan performa pengindeksan secepat aplikasi berbasis Rust native.

---

## 3. Arsitektur Teknis & Tech Stack (Rust Ecosystem)

### 3.1. Desain Modular (Cargo Workspace)

Untuk menjaga kualitas kode, kemudahan *unit testing* tanpa layar GUI, dan kecepatan kompilasi selama pengembangan, proyek dibagi ke dalam *Cargo Workspace*:

- **`loom-core`:** Library murni Rust (tanpa dependensi GTK) yang menangani pembacaan *Vault*, *parsing* Markdown & YAML Frontmatter, manajemen `.loom/project.toml`, pengindeksan SQLite (`[[WikiLinks]]`, *backlinks*, *word count*), sistem *Snapshot*, serta mesin kompilasi ekspor.
- **`loom-app`:** Aplikasi desktop native Linux berbasis **GTK4 + Libadwaita + Relm4** yang mengonsumsi `loom-core`.

### 3.2. Tumpukan Teknologi (Crates)

| Komponen | Crate / Teknologi | Kegunaan & Catatan Arsitektur |
| :--- | :--- | :--- |
| **GUI Framework** | `gtk4` + `libadwaita` + `relm4` | Antarmuka *native* Linux mengikuti GNOME HIG dengan manajemen *state* reaktif bergaya Elm. |
| **Komponen Editor** | `sourceview5` (`GtkSourceView 5`) | Mendukung *syntax highlighting*, *line wrapping*, *text tags* dinamis, dan manipulasi tampilan teks tingkat lanjut. |
| **Markdown Parser** | `pulldown-cmark` | Parser Markdown cepat dengan dukungan *byte-offset range* untuk kebutuhan *Live-Preview* dan kompilasi naskah. |
| **Indeks & Relasi Lokal** | `rusqlite` (SQLite *embedded*) | Menyimpan *cache* lokal di `.loom/index.db` untuk relasi `[[WikiLinks]]`, `#tags`, *word count* per berkas, dan pencarian instan. Dapat dibangun ulang kapan saja dari berkas `.md`. |
| **Konfigurasi & Metadata** | `serde`, `toml`, `serde_yml` | Membaca konfigurasi `.loom/project.toml` dan memproses YAML Frontmatter di bagian atas berkas `.md` (menggunakan alternatif aktif pengganti `serde_yaml` yang telah diarsipkan). |
| **Identitas Berkas** | `ulid` | Menghasilkan ID unik pendek di Frontmatter/indeks agar urutan adegan dan tautan tetap utuh meskipun nama berkas diubah di luar aplikasi. |
| **Pemantau Berkas** | `notify` | Mendeteksi perubahan, pembuatan, atau pemindahan berkas `.md` jika diedit melalui aplikasi eksternal atau `git`. |
| **Ekspor PDF** | `typst` *(probe runtime, opsional)* | Menghasilkan PDF berstandar industri percetakan secara *native* tanpa LaTeX/Pandoc. **Bukan** *feature flag* Cargo: aplikasi memeriksa keberadaan biner `typst` di `PATH` saat runtime, dan bila tidak ada otomatis memakai penulis PDF 1.7 murni Rust (`pdf_export.rs`). Karena itu PDF selalu bisa diekspor, hanya kualitas tipografinya yang berbeda. Catatan: biner `typst` **tidak** dibundel di Flatpak, jadi pengguna Flatpak selalu mendapat jalur fallback. |
| **Ekspor eBook & Dokumen** | `epub-builder`, `docx-rs` | Mengekspor naskah langsung menjadi format `.epub` dan `.docx` untuk kebutuhan pengiriman ke penerbit/editor. |

---

## 4. Fitur Utama (Functional Requirements)

### 4.1. Manajemen Proyek & "The Binder" (Sidebar Kiri)

- **Local-First Vault:** Proyek hanyalah direktori biasa di komputer pengguna yang berisi berkas `.md` murni (ramah *backup* cloud maupun `git`).
- **Pemisahan Kategori Utama:**
  1. **Manuscript (Naskah):** Berisi hierarki Bagian (*Part* opsional), Folder Bab (*Chapter*), dan Berkas Adegan (*Scene*).
  2. **Worldbuilding (Lore):** Berisi folder Karakter, Lokasi, Item, Organisasi, dan Riset.
- **Custom Ordering (Drag-and-Drop):** Urutan bab dan adegan tidak bergantung pada abjad nama berkas, melainkan diatur bebas via *Drag-and-Drop* dan disimpan di `.loom/project.toml`.
- **Label & Status Adegan:** Setiap adegan dapat diberi penanda status (`To Do`, `First Draft`, `Revised`, `Final`) dan label warna (misal sudut pandang/POV karakter) yang tampak sebagai indikator visual di Binder.
- **Trash / Arsip Naskah:** Adegan yang dihapus dari Binder tidak langsung musnah dari disk, melainkan dipindahkan ke folder `.loom/trash/` agar penulis aman bereksperimen memotong adegan.

### 4.2. Editor Markdown Khusus Fiksi (Panel Tengah)

- **Hybrid Live-Preview & Source Toggle:** Teks diformat langsung (*Bold*, *Italic*, *Heading*, kutipan), di mana simbol sintaks Markdown (`**`, `*`, `#`) disembunyikan dan hanya muncul pada baris aktif tempat kursor berada. Tersedia pintasan cepat untuk beralih ke *Source Mode* murni tanpa pergeseran tata letak.
- **Smart Typography untuk Fiksi:** Konversi opsional saat mengetik khusus kebutuhan sastra: `--` menjadi *em-dash* (`—`), `...` menjadi elipsis (`…`), dan tanda petik lurus (`"..."` / `'...'`) menjadi *smart curly quotes* (`“...”` / `‘...’`).
- **Typewriter Scrolling:** Opsi mengunci baris yang sedang diketik agar selalu berada di tengah layar secara vertikal.
- **Focus Mode:** Meredupkan (*dimming opacity*) seluruh paragraf lain kecuali paragraf atau kalimat yang sedang aktif diketik.
- **Continuous Mode (*Scrivenings*):** Mengklik "Folder Bab" akan menampilkan seluruh berkas "Adegan" di dalamnya secara berurutan dalam satu tampilan gulir utuh (diimplementasikan sebagai tumpukan komponen editor berbatas pemisah tipis agar riwayat *Undo/Redo* dan penyimpanan per berkas tetap terisolasi dengan aman).

### 4.3. Sistem Worldbuilding & WikiLinks (Ala Obsidian)

- **Auto-complete `[[WikiLinks]]` & Alias:** Mengetik `[[` di dalam naskah memunculkan *popover* pencarian cepat Karakter, Lokasi, atau catatan lain. Mendukung sintaks alias `[[Nama Lengkap Karakter|Panggilan]]` agar alur kalimat novel tetap alami.
- **Hover Preview:** Mengarahkan kursor tetikus (*mouse*) ke atas `[[Nama Karakter]]` memunculkan kartu pratinjau berisi ringkasan profil dan properti utama tanpa harus berpindah berkas.
- **YAML Frontmatter UI:** Metadata di awal berkas Markdown (contoh: `peran: Antagonis`, `usia: 27`, `lokasi_awal: Benteng Utara`) di-render sebagai tabel properti interaktif yang rapi di bagian atas catatan, bukan teks YAML mentah.

### 4.4. Panel Inspektur & Konteks (Sidebar Kanan)

- **Sinopsis & Catatan Adegan:** Area teks ringkas untuk menulis sinopsis adegan (yang otomatis tampil pada kartu *Corkboard*) serta catatan revisi pribadi (*author notes*) yang tidak ikut tercetak saat ekspor.
- **Backlinks (Tautan Balik):** Menampilkan daftar seluruh Bab dan Adegan tempat suatu Karakter, Lokasi, atau Item disebutkan lengkap dengan cuplikan kalimat konteksnya (*mention context*).
- **Split View (Referensi Silang):** Kemampuan membagi panel tengah menjadi dua kolom berdampingan—misalnya menulis Bab 4 di sisi kiri sambil membuka lembar profil Karakter atau peta lokasi di sisi kanan.

### 4.5. Alat Bantu Penulis (Novel Tools)

- **Statistik & Target Kata (*Word Count*):**
  - Penghitung kata *real-time* (per adegan, per bab, dan total keseluruhan *Manuscript*—tidak mencampur kata dari folder *Worldbuilding*).
  - Target Harian (*Daily Writing Goal*) dan Target Naskah dengan indikator *progress bar* yang memotivasi tanpa mengganggu.
- **Corkboard View (Papan Kartu):** Mengubah tampilan panel tengah menjadi kisi-kisi kartu indeks (*index cards*) yang menampilkan judul, sinopsis, label POV, status draf, dan jumlah kata setiap adegan. Kartu dapat digeser (*drag-and-drop*) untuk merombak alur cerita secara visual.
- **Snapshot Lokal:** Kemampuan mengambil "potret" versi adegan sebelum melakukan perombakan besar, serta membandingkan (*diff*) atau memulihkan draf lama kapan saja (disimpan secara lokal di `.loom/snapshots/`).

### 4.6. Compiler & Ekspor (Penerbitan)

- **Penggabungan Pintar:** Menggabungkan seluruh berkas di dalam bagian **Manuscript** sesuai urutan di Binder menjadi satu kesatuan naskah utuh (otomatis membersihkan sintaks `[[WikiLinks]]` menjadi teks biasa atau sesuai aliasnya).
- **Kustomisasi Format Buku:**
  - Mengganti pemisah adegan (`***` atau `---`) menjadi ornamen tipografi (*dinkus* / *fleuron*).
  - Pembuatan halaman judul otomatis, daftar isi, penomoran bab otomatis, serta pilihan *preset* format (misal: *Standard Manuscript Format* untuk pengiriman ke penerbit, atau *Trade Paperback* siap cetak).
- **Format Ekspor Satu Klik:**
  1. **`.md`** (Berkas Markdown tunggal bersih)
  2. **`.epub`** (eBook standar dengan sampul dan metadata buku)
  3. **`.pdf`** (Tipografi buku cetak via *engine* `typst`)
  4. **`.docx`** (Dokumen Microsoft Word/LibreOffice untuk kolaborasi bersama editor)

---

## 5. Struktur Direktori Vault (`.loom/`)

Agar tetap transparan dan ramah terhadap sistem kontrol versi (`git`), struktur folder proyek pengguna dirancang sebagai berikut:

```text
Novel-Saya/
├── .loom/
│   ├── project.toml       # Metadata buku, urutan Bab/Adegan (Binder), target kata
│   ├── index.db           # Cache SQLite (WikiLinks, tags, statistik) — dapat di-gitignore
│   ├── snapshots/         # Riwayat snapshot per adegan
│   └── trash/             # Adegan/catatan yang dihapus sementara
├── Manuscript/
│   ├── Bab-01/
│   │   ├── 01-pertemuan-awal.md
│   │   └── 02-jejak-di-pelabuhan.md
│   └── Bab-02/
│       └── 01-keberangkatan.md
└── Worldbuilding/
    ├── Characters/
    │   └── arya-wijaya.md
    ├── Locations/
    │   └── pelabuhan-kabut.md
    └── Lore/
        └── sistem-sihir.md
```

---

## 6. Desain Antarmuka & Pengalaman Pengguna (UI/UX)

- **Pedoman Desain:** Mengikuti **GNOME Human Interface Guidelines (HIG)** dengan widget modern `Libadwaita` (`AdwNavigationSplitView` / `AdwOverlaySplitView`, `AdwHeaderBar`, `AdwToast`).
- **Tata Letak 3 Kolom Adaptif:**
  - `[ Binder Kiri ] | [ Editor Tengah / Corkboard ] | [ Inspektur Kanan ]`
  - Kedua sidebar dapat disembunyikan secara independen atau serentak.
- **Pintasan Keyboard Utama (*Keyboard-First Workflow*):**
  - `Ctrl + Shift + D`: *Distraction-Free / Zen Mode* (menyembunyikan kedua sidebar dan meminimalkan header).
  - `Ctrl + K` / `Ctrl + P`: *Quick Switcher* untuk melompat cepat antar adegan atau catatan *lore*.
  - `Ctrl + S`: Simpan manual & ambil *Snapshot* opsional (`Ctrl + Shift + S`).
  - `Ctrl + \`: Menampilkan/menyembunyikan Binder kiri.
  - `Ctrl + Alt + I`: Menampilkan/menyembunyikan Inspektur kanan.
- **Tema Tampilan & Tipografi:**
  - *Light Mode* (Kertas bersih berkonsep kontras lembut).
  - *Dark Mode* (Terintegrasi otomatis dengan preferensi sistem Linux / `xdg-desktop-portal`).
  - *Sepia / Warm Paper Mode* (Nyaman untuk mata saat membaca atau menyunting berjam-jam).
  - Dukungan kustomisasi jenis huruf (*Serif* untuk prosa seperti Literata/Merriweather, atau *Monospace* untuk penyuntingan struktural), ukuran huruf, lebar kolom teks maksimum (*max line width*), dan spasi antarbaris.

---

## 7. Kebutuhan Non-Fungsional (Non-Functional Requirements)

- **Performa:**
  - Waktu buka aplikasi (*cold start*) di bawah **0,5 detik** pada SSD standar.
    *Cara verifikasi:* `cargo run --release -p loom-core --example bench_vault_large`
    untuk jalur baca vault, lalu prosedur GUI di [`PERFORMANCE.md`](PERFORMANCE.md).
  - Penggunaan memori (RAM) saat *idle* di bawah **80 MB**.
  - Tetap responsif tanpa jeda ketikan (*input lag* < 16ms) untuk proyek novel berukuran **150.000+ kata** (ratusan berkas adegan dan catatan *lore*).
- **Keamanan & Integritas Data:**
  - *Auto-save* non-destruktif menggunakan penulisan atomik (*atomic file write*: tulis ke berkas sementara lalu `rename`) setiap kali pengguna berhenti mengetik selama **2 detik** atau berpindah berkas, mencegah korupsi berkas saat listrik padam/sistem *crash*.
  - Penanganan konflik yang aman apabila berkas yang sedang dibuka dimodifikasi dari luar aplikasi (terdeteksi oleh `notify`).
- **Distribusi Ekosistem Linux:**
  - **Target Utama:** **Flatpak** (Flathub) dengan izin *filesystem portal* yang rapi agar kompatibel lintas distribusi.
  - **Target Sekunder:** Paket **AUR** (Arch Linux), `.deb` (Debian/Ubuntu), `.rpm` (Fedora), dan `AppImage`.

- **Strategi Platform:** Loom **Linux-only hingga 1.0**. Keputusan, alasan, konsekuensi teknis, syarat, dan jalur porting pasca-1.0 didokumentasikan di [`PLATFORM_STRATEGY.md`](PLATFORM_STRATEGY.md). Ringkasnya: `loom-core` 100% bebas GTK dan portabel; `loom-app` terikat GTK4. Porting = menulis ulang lapisan UI, jadi tidak dimulai sebelum 1.0 stabil di Flathub.

---

## 8. Peta Jalan Pengembangan (Development Roadmap)

Pengembangan dibagi menjadi **4 Fase terukur** agar rilis awal cepat tercapai dan terhindar dari *scope creep*:

### Fase 1: Fondasi & MVP (Bulan 1–2)
- Inisialisasi *Cargo Workspace* (`loom-core` dan `loom-app`) dengan `Relm4` + `gtk4` + `libadwaita`.
- Implementasi tata letak 3 kolom responsif beserta *Distraction-Free Mode*.
- Membuka folder *Vault* lokal dan memindai pohon direktori `.md` di Sidebar Kiri (Binder).
- Integrasi `sourceview5` untuk membuka, mengedit, dan menyimpan berkas `.md` secara atomik (*auto-save* 2 detik).
- Fitur penghitung kata (*word count*) dasar *real-time* di bilah status.

### Fase 2: Fitur Inti Novelis (Bulan 3–4)
- Spesifikasi dan implementasi `.loom/project.toml` beserta *ULID* berkas untuk mendukung urutan Bab & Adegan kustom (*Drag-and-Drop*), status draf, dan folder `.loom/trash/`.
- Implementasi *Focus Mode*, *Typewriter Scrolling*, *Smart Typography*, dan tema *Sepia*.
- Pembuatan Panel Inspektur Kanan (Sinopsis adegan, catatan penulis, dan metadata status).
- Implementasi *Continuous Mode (Scrivenings)* untuk membaca/mengedit satu bab penuh, serta fitur *Snapshot* lokal.
- Fitur *Daily Writing Goal* dan statistik proyek.

### Fase 3: Integrasi Fitur "Obsidian" & Worldbuilding (Bulan 5–6)
- Integrasi SQLite (`rusqlite`) dan `notify` di `loom-core` untuk mengindeks seluruh berkas secara *real-time* di latar belakang.
- Implementasi parser `[[WikiLinks]]` (termasuk dukungan alias) dan `#tags`.
- Pembuatan *popover Auto-complete* saat mengetik `[[`, *Hover Preview*, serta panel *Backlinks* di Inspektur Kanan.
- Pembuatan antarmuka formulir properti *YAML Frontmatter* dan mode layar belah (*Split View*).
- Implementasi *Hybrid Live-Preview* Markdown di `GtkSourceView 5` menggunakan rentang *byte-offset* `pulldown-cmark`.

### Fase 4: Corkboard, Compiler & Rilis Publik (Bulan 7+)
- Implementasi tampilan *Corkboard* (Papan Kartu interaktif dengan *drag-and-drop*).
- Pembuatan mesin *Manuscript Compiler* (pembersihan `[[WikiLinks]]`, pemisah adegan tipografis, halaman judul otomatis).
- Integrasi ekspor ke `.md` tunggal, `.epub` (`epub-builder`), `.pdf` (`typst`), dan `.docx` (`docx-rs`).
- Pemolesan aksesibilitas, lokalisasi bahasa (Bahasa Indonesia & Bahasa Inggris), pengemasan **Flatpak**, serta pengujian lintas distro (Fedora, Ubuntu, Arch Linux).

---

## 9. Batasan Ruang Lingkup V1.0 (Out of Scope)

Agar fokus rilis versi `1.0` tetap tajam dan selesai tepat waktu, fitur berikut **sengaja ditunda** ke versi pasca-1.0:
- Sinkronisasi awan berpemilik (*proprietary cloud sync*) dan kolaborasi *real-time* multipengguna (pengguna dapat memakai Git, Syncthing, atau Nextcloud karena berbasis *plain-text*).
- Tampilan *Graph View* visual dua dimensi bergaya jaring laba-laba (fokus V1.0 adalah *Backlinks* dan *Hover Preview* yang jauh lebih fungsional saat menulis novel).
- Versi Windows, macOS, atau Mobile (fokus 100% menjadi aplikasi *first-class citizen* terbaik di Linux). Keputusan ini bersifat resmi dan dijabarkan di [`PLATFORM_STRATEGY.md`](PLATFORM_STRATEGY.md), termasuk syarat & jalur bila kelak ditinjau ulang pasca-1.0.
- Integrasi *Generative AI* bawaan di dalam editor (menjaga aplikasi tetap ringan, privat, dan murni berfokus pada kerajinan menulis manusia).
