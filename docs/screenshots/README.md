# Tangkapan Layar (Screenshots)

Folder ini menyimpan screenshot/GIF resmi Loom yang ditampilkan di README.
Saat ini folder masih kosong — screenshot asli **belum diambil** karena
pengambilan gambar membutuhkan mesin Linux dengan GUI (GTK4/Libadwaita).

## Cara mengambil screenshot

1. Jalankan aplikasi dengan contoh vault:

   ```bash
   cargo run -p loom-app -- examples/sample-vault
   ```

2. Ambil gambar untuk tampilan berikut (PNG, lebar disarankan ≥ 1280px):

   | Berkas | Tampilan |
   |--------|----------|
   | `editor.png` | Editor utama dengan Binder, naskah, dan Inspektur |
   | `corkboard.png` | Corkboard View (`Ctrl+Shift+C`) |
   | `compiler.png` | Dialog The Compiler (`Ctrl+Shift+E`) |
   | `wikilink.png` | Hover Preview / autocomplete `[[WikiLink]]` (opsional, GIF lebih baik) |

3. Simpan di folder ini, lalu pasang di README pada bagian
   "Tangkapan Layar" dengan path relatif, contoh:

   ```markdown
   ![Editor Loom](docs/screenshots/editor.png)
   ```

4. Pastikan tidak ada data pribadi (nama pengguna, path home, isi naskah
   pribadi) yang ikut ter-capture. Gunakan `examples/sample-vault` saja.

> Jangan mengarang screenshot dengan alat generate gambar — tampilkan
> tangkapan layar asli dari aplikasi agar tidak menyesatkan pengguna.
