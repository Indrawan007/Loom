# Performa — Loom

> Cara mengukur performa Loom pada mesin Anda sendiri, apa yang sudah diukur,
> dan apa yang **belum**. Dokumen ini menjawab item rencana `3.4` di
> `docs/IMPROVEMENT_PLAN.md`.

**Aturan utama dokumen ini:** tidak ada angka performa yang dikutip tanpa
perintah yang bisa dijalankan ulang untuk memverifikasinya.

---

## 1. Ringkasan status

| Klaim PRD §7 | Sudah diukur? | Catatan |
| :--- | :--- | :--- |
| Cold start < 0,5 dtk | **Sebagian** | Yang diukur: waktu *baca vault* (scan + parse + indeks SQLite) lewat `bench_vault_large`. Waktu tampil jendela GTK butuh pengukuran manual di mesin ber-GUI. |
| RAM idle < 80 MB | **Belum** | Butuh aplikasi berjalan; dapat diukur dengan `smem`/`ps_mem` saat GUI terbuka. |
| Input lag < 16 ms pada 150.000+ kata | **Belum** | Butuh GUI + GtkSourceView; tidak dapat diukur headless. |
| Responsif pada ratusan berkas | **Sebagian** | Jalur baca, indeks, pencarian, hover, dan backlink sudah terukur dan diskalakan per berkas/kueri. |

Alat ukurnya sudah ada di repo, jadi klaim di atas dapat diverifikasi ulang
kapan pun — termasuk untuk mendeteksi regresi.

---

## 2. Cara mengukur (headless, tanpa GTK)

```bash
# 1.000 berkas .md (500 adegan ~750 kata + 500 catatan lore), 25 bab
cargo run --release -p loom-core --example bench_vault_large

# Skala yang disebut PRD: novel 150.000+ kata
cargo run --release -p loom-core --example bench_vault_large -- \
    --scenes 2000 --lore 1000 --chapters 40

# Vault nyata (naskah Anda)
cargo run --release -p loom-core --example bench_vault_large -- --vault ~/Novel

# Simpan hasil untuk dibandingkan antar versi
cargo run --release -p loom-core --example bench_vault_large -- \
    --scenes 1000 --lore 500 --json "/tmp/loom-bench-$(git rev-parse --short HEAD).json"
```

> **Penting: `--` wajib ada sebelum opsi milik benchmark.**
> Semua di kiri `--` milik Cargo (`--release`, `-p`, `--example`), semua di
> kanan `--` milik program. Tanpa `--`, Cargo akan protes
> `unexpected argument '--scenes' found`. Ini mudah hilang saat baris perintah
> disalin dari dokumen yang di-*wrap* atau disambung dengan `\`.

Kalau sudah pernah build, lebih ringkas dan bebas masalah `--`:

```bash
# Kompilasi sekali
cargo build --release -p loom-core --example bench_vault_large

# Lalu jalankan binary-nya langsung; semua argumen otomatis milik program
./target/release/examples/bench_vault_large --scenes 2000 --lore 1000 --chapters 40

# Bantuan opsi
./target/release/examples/bench_vault_large --help
```

Selalu pakai `--release`. Angka dari build `debug` tidak mewakili apa pun
(Rust debug 5–20× lebih lambat pada jalur parse/alloc).

Vault sintetis dibuat di direktori sementara dan dihapus otomatis. Pakai
`--seed-dir <DIR>` bila ingin menyimpannya (mis. untuk diuji di GUI).

### Apa yang diukur

| Metrik | Jalur kode nyata |
| :--- | :--- |
| Parse + hitung kata | `parse_document` + `TextStats::compute` per berkas — dipakai setiap kali vault dipindai |
| Buka vault dingin | `Vault::open`: scan direktori → parse semua `.md` → sort binder → `VaultIndex::rebuild_all` |
| Rebuild indeks | `VaultIndex::rebuild_all` (SQLite: dokumen, wikilink, tag) |
| Buka vault hangat | `Vault::open` dengan `index.db` yang sudah ada |
| Quick search | `Vault::quick_search` — dijalankan tiap ketikan di `Ctrl+K` |
| Hover preview | `Vault::resolve_hover_preview` — dijalankan saat kursor berhenti di `[[WikiLink]]` |
| Backlinks | `Vault::backlinks_for_path` — dijalankan saat Inspektur dibuka |
| `manuscript_chapters()` | Diukur per panggilan, karena dipanggil dari `#[watch]` di UI (lihat §4) |

### Cara membaca hasilnya

Yang penting **bukan** angka absolutnya, melainkan:

1. **Rasio dingin vs hangat.** Kalau `Vault::open` hangat masih semahal dingin,
   artinya indeks SQLite tidak memberi manfaat dan itu bug performa nyata.
2. **Biaya per berkas/per kueri.** Kolom "Per unit" harus stabil saat jumlah
   berkas dinaikkan. Kalau `ms/kueri` naik linear terhadap jumlah berkas,
   ada kueri tanpa indeks (table scan).
3. **Perbandingan antar commit.** Jalankan dengan `--json` pada commit lama dan
   baru, bandingkan angkanya. Inilah gunanya membuat alat ini.

---

## 3. Yang belum bisa diukur headless

| Hal | Cara mengukur |
| :--- | :--- |
| Cold start sampai jendela tampil | Jalankan `GDK_DEBUG=frames` atau ukur dengan `hyperfine 'timeout 2 ./target/release/loom examples/sample-vault'`; idealnya instrumentasi `Instant` dari `main()` sampai `view!` pertama. |
| RAM idle | `ps_mem -p $(pgrep -f target/release/loom)` atau `smem -P loom` setelah aplikasi terbuka 30 detik. |
| Input lag editor | Ketik paragraf panjang di adegan 5.000 kata + 1.000 berkas terbuka; amati apakah ada jeda. Ukur dengan `perf record` bila perlu. |
| Scroll & render Live-Preview | Buka adegan terpanjang, gulir cepat; ukur frame drop dengan `GDK_DEBUG=frames` (GTK4 menampilkan statistik frame). |

Hasil pengukuran GUI sebaiknya dicatat di issue dengan format:
mesin/CPU, ukuran vault, angka sebelum & sesudah perubahan.

### Typewriter Scrolling tidak lagi memakai gulir beranimasi

Sejak perbaikan peringatan `Gdk-WARNING` (lihat §4), `scroll_to_mark` dipanggil
dengan `animated = false` (`TYPEWRITER_SCROLL_ANIMATED`) dan permintaan gulir
untuk offset kursor yang sama dibuang. Centering baris aktif tetap bekerja
(marginal 260 px di atas & bawah), hanya tidak ada animasi halusnya. Bila kelak
animasi ingin dikembalikan, pastikan hanya ada **satu** pemicu per ketikan —
kalau tidak, peringatan frame GDK akan muncul lagi.

---

## 4. Peringatan `Gdk-WARNING` yang tidak berbahaya

Saat aplikasi berjalan, GTK/GDK kadang mencetak:

```text
Gdk-WARNING: gdk_frame_timings_discarded() called on already presented frame.
Gdk-WARNING: Duplicate call to gdk_frame_timings_presented() with different values:
             presentation time is 16.665ms off from expected
```

**Artinya:** buku besar *frame timing* di dalam GDK tidak konsisten. Kedua pesan
berasal dari pelacakan frame GTK (`GdkFrameClock`), bukan dari kode Loom. 16,665 ms
≈ satu frame pada 60 Hz.

**Dampak ke data: tidak ada.** Ini murni soal pelaporan timing render; dokumen
tidak tersentuh. Aman diabaikan bila UI terlihat normal.

**Kapan muncul:** bergantung pada compositor (Mutter/Wayland), driver GPU, dan
backend render. Bisa muncul saat idle tanpa interaksi apa pun.

**Bila ingin dihilangkan** (bukan diperbaiki — ini lingkungan grafis):

```bash
GSK_RENDERER=cairo ./target/debug/loom examples/sample-vault
GDK_BACKEND=x11 ./target/debug/loom examples/sample-vault
```

**Satu pemicu yang berasal dari aplikasi, sudah dikurangi:** Typewriter Scrolling
memusatkan baris aktif di tengah layar. Sebelumnya `scroll_to_mark(...)` dipanggil
dengan animasi untuk **setiap** ketikan, dan dipanggil dua kali untuk satu ketikan
(`connect_changed` + `connect_cursor_position_notify`). Animasi viewport yang
saling tumpang tindih adalah operasi frame-heavy khas yang memicu peringatan di
atas. Sejak perbaikan ini:

- permintaan gulir untuk offset kursor yang sama dibuang (`LAST_TYPEWRITER_OFFSET`),
- gulir tidak lagi beranimasi (`TYPEWRITER_SCROLL_ANIMATED = false`),
- baris aktif tetap dipusatkan di tengah layar (marginal 260 px tidak berubah).

Bila peringatan masih muncul, sumbernya di luar aplikasi (compositor/driver) —
pakai `GDK_DEBUG=frames` untuk melihat detailnya.

---

## 5. Temuan arsitektural yang relevan

- **`Vault::open` selalu memanggil `VaultIndex::rebuild_all`**
  (`vault.rs:99`; `reload()` juga di `vault.rs:185`). Artinya setiap
  kali vault dibuka, seluruh indeks SQLite dibangun ulang dari nol — DB yang
  sudah ada tidak dipakai sebagai cache. Bench di atas mengukur persis ini
  (kolom "dingin" dan "hangat" akan mirip bila perilaku ini tidak berubah).
  Kandidat optimasi berikutnya: bandingkan mtime/ukuran berkas dan hanya
  reindex yang berubah.
- **Isi berkas dibaca & di-parse dua kali saat buka vault.**
  `scan_markdown_dir` membaca berkas lalu memanggil `parse_document` +
  `TextStats::compute` (lewat `apply_parsed_metadata`); setelah itu
  `rebuild_all` **membaca ulang setiap berkas** (`read_text_file(&entry.path)`)
  untuk memasukkan wikilink & tag ke SQLite. Pada vault besar, biaya I/O dan
  parsing ini berlipat dua. Kandidat optimasi: teruskan `raw` yang sudah dibaca
  ke `rebuild_all`, atau simpan hash konten di entri.
- **Watcher tidak menambah biaya baca.** `VaultWatcher::start` hanya
  mendaftarkan `notify`; biaya utamanya ada di event, bukan saat start.
- **Baris statistik UI memanggil `fs::read_dir` setiap repaint.** `App::vault_stats_line()`
  dan `App::binder_project_subtitle()` ada di dalam `#[watch]` pada `view!`
  (`app.rs:1099` dan `app.rs:2162`; `fs::read_dir`-nya di `vault.rs:451`), jadi
  keduanya dijalankan ulang pada setiap update UI. Keduanya memanggil
  `vault.manuscript_chapters()`, yang melakukan `fs::read_dir` ke `Manuscript/`
  untuk mencari folder bab. Pada vault dengan puluhan bab ini berarti puluhan
  syscall per repaint — dan repaint terjadi setiap kali state berubah (termasuk
  tiap penekanan tombol saat mengetik). Metrik "manuscript_chapters() per
  panggilan" pada benchmark mengukur biaya ini secara langsung. Perbaikan yang
  disarankan: cache hasilnya di `App` dan segarkan hanya saat vault berubah
  (`ReloadVault` / `ExternalFilesChanged`).

Keempat hal di atas adalah kandidat optimasi **setelah** ada angka dari mesin
nyata — bukan sebelum. Mengoptimalkan tanpa mengukur adalah cara tercepat
menambah kompleksitas tanpa manfaat. Urutannya tercatat sebagai item `2.7` di
`docs/IMPROVEMENT_PLAN.md`.

---

## 6. Baseline

Belum ada baseline resmi yang dicatat, karena baseline hanya sah bila disertai
spesifikasi mesin. Format yang dipakai saat mencatat:

```text
Commit:      <sha>
Mesin:       <CPU> / <RAM> / <penyimpanan: SSD/NVMe>
Vault:       1.000 berkas (1.008 entri), ~400.000 kata
Cold open:   <xx> ms      Warm open: <xx> ms
Parse:       <x.xx> ms/berkas   Rebuild indeks: <x.xx> ms/entri
Search:      <x.xx> ms/kueri    Hover: <x.xx> ms/kueri   Backlinks: <x.xx> ms/adegan
```

Simpan hasil `--json` sebagai lampiran issue agar dapat direproduksi.

---

## 7. Di CI

CI menjalankan benchmark pada vault kecil (150 berkas) sebagai **smoke test**,
bukan pembanding performa: tujuannya memastikan contoh tetap dapat dikompilasi
dan dijalankan, sehingga alat ukur ini tidak membusuk. Runner CI bersifat
*shared* dan bervariasi, jadi angkanya tidak layak dijadikan patokan.
