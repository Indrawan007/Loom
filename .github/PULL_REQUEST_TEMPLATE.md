## Ringkasan

<!-- Apa yang berubah dan mengapa? Satu PR = satu perubahan kecil. -->

## Jenis perubahan

- [ ] Bug fix
- [ ] Fitur baru
- [ ] Refactor (tanpa ubah perilaku)
- [ ] Dokumentasi / lisensi / template
- [ ] Lainnya:

## Checklist

- [ ] `cargo fmt --check` bersih
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` bersih
- [ ] `cargo test -p loom-core` hijau (dan `cargo test --workspace` bila menyentuh `loom-app`)
- [ ] `CHANGELOG.md` diperbarui pada bagian `[Unreleased]`
- [ ] Tidak ada perubahan perilaku di luar yang dijelaskan di atas

## Catatan untuk reviewer

<!-- Hal yang perlu diperhatikan khusus, mis. file yang dipindah tanpa ubah isi. -->
