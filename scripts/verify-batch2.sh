#!/usr/bin/env bash
# Verifikasi Batch 2 Loom — jalankan di mesin Linux dengan Rust + GTK4 dev headers.
# Semua langkah harus hijau sebelum lanjut ekstraksi app.rs (item 2.1/2.6).
#
# Pakai:  bash scripts/verify-batch2.sh
set -euo pipefail

cd "$(dirname "$0")/.."

echo "==> 1/5 cargo fmt --check"
cargo fmt --check

echo "==> 2/5 cargo clippy (warnings = error, sama seperti CI)"
cargo clippy --workspace --all-targets -- -D warnings

echo "==> 3/5 cargo test -p loom-core (engine, tanpa GUI)"
cargo test -p loom-core

echo "==> 4/5 cargo test --workspace di bawah Xvfb (termasuk test GUI)"
if command -v xvfb-run >/dev/null 2>&1; then
  xvfb-run -a cargo test --workspace --all-targets
else
  echo "    xvfb-run tidak ditemukan — menjalankan tanpa Xvfb (test GUI mungkin gagal)."
  echo "    Pasang xvfb: sudo apt install xvfb xauth dbus-x11"
  cargo test --workspace --all-targets
fi

echo "==> 5/5 Generate & tunjukkan Cargo.lock (temuan audit 2.5)"
cargo generate-lockfile
ls -l Cargo.lock
git status --short Cargo.lock || true

echo
echo "SELESAI — semua langkah hijau. Commit Cargo.lock, lalu kabari untuk lanjut ekstraksi state.rs."
