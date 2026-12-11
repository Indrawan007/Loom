# Berkontribusi ke Loom

Terima kasih sudah tertarik berkontribusi! Loom adalah studio penulisan novel
berbasis Markdown untuk Linux (Rust + GTK4 + Libadwaita + Relm4). Dokumen ini
menjelaskan cara menyiapkan lingkungan, menjalankan test, dan mengajukan
perubahan.

> Status proyek saat ini: **0.1.0 (Alpha)**. Lihat
> [`docs/IMPROVEMENT_PLAN.md`](docs/IMPROVEMENT_PLAN.md) untuk daftar
> perbaikan yang sedang dikerjakan bertahap.

## Prasyarat

Di Ubuntu 24.04+ / Debian 13+ / Pop!_OS / Linux Mint:

```bash
sudo apt install build-essential pkg-config libgtk-4-dev libadwaita-1-dev libgtksourceview-5-dev
```

Di Fedora:

```bash
sudo dnf install gcc pkgconf-pkg-config gtk4-devel libadwaita-devel gtksourceview5-devel
```

Di Arch Linux / EndeavourOS / Manjaro:

```bash
sudo pacman -S base-devel pkgconf gtk4 libadwaita gtksourceview5
```

Selain itu pasang toolchain Rust stabil (lihat `rust-version = "1.80"` di
`Cargo.toml` workspace).

## Menjalankan & Menguji

```bash
# Format kode
cargo fmt --check

# Lint (CI menjalankan ini dengan -D warnings, jadi harus bersih)
cargo clippy --workspace --all-targets -- -D warnings

# Test engine (tanpa GUI)
cargo test -p loom-core

# Test seluruh workspace (butuh Xvfb untuk test GUI)
xvfb-run -a cargo test --workspace --all-targets

# Jalankan aplikasi dengan contoh vault
cargo run -p loom-app -- examples/sample-vault
```

## Aturan Kontribusi

1. **Satu perubahan kecil per PR.** Jangan campur refactor besar dengan fitur
   baru dalam satu PR. Lihat Batch 2 di `docs/IMPROVEMENT_PLAN.md` — pecah
   `app.rs` dilakukan satu ekstraksi per PR.
2. **Jangan ubah perilaku saat refactor.** Refactor harus murni pemindahan
   kode; perubahan perilaku diajukan terpisah.
3. **Tambah test untuk logika baru di `loom-core`.** Logika yang bisa diuji
   tanpa GUI wajib punya unit/integration test.
4. **Hindari `unwrap()`/`expect()` pada jalur input pengguna.** Gunakan
   `Result`/`Option` dan tampilkan error yang ramah di UI. `unwrap()` hanya
   untuk test atau kondisi yang terbukti mustahil gagal.
5. **Perbarui `CHANGELOG.md`** pada bagian `[Unreleased]` untuk setiap
   perubahan yang terlihat pengguna.
6. **Gunakan bahasa Indonesia atau English** untuk commit message dan PR —
   keduanya diterima. Jelaskan *mengapa*, bukan hanya *apa*.

## Checklist Pull Request

- [ ] `cargo fmt --check` bersih
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` bersih
- [ ] `cargo test -p loom-core` hijau (dan `cargo test --workspace` bila
      menyentuh `loom-app`)
- [ ] `CHANGELOG.md` diperbarui
- [ ] Tidak ada perubahan perilaku di luar yang dijelaskan di deskripsi PR

## Lisensi

- `crates/loom-core` — [MIT](LICENSE-MIT)
- `crates/loom-app` — [GPL-3.0-or-later](LICENSE-GPL-3.0)

Dengan berkontribusi, kamu menyetujui kode yang kamu kirimkan dilisensikan
sesuai lisensi crate tempat kode tersebut berada.
