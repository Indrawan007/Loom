#!/usr/bin/env python3
"""Validasi `examples/sample-vault` tanpa dependensi eksternal (khusus stdlib).

Memeriksa hal-hal yang membuat Loom gagal memuat vault dengan rapi:

1. Setiap berkas `.md` dibuka dengan blok frontmatter `---` ... `---`.
2. Frontmatter punya `id` dan `title` yang tidak kosong.
3. `id` berbentuk ULID (26 karakter Crockford base32) dan unik antar berkas.
4. Setiap `[[WikiLink]]` menunjuk ke berkas dengan `title` yang cocok
   (alias `[[target|label]]` didukung).
5. `binder.manuscript_order` di `.loom/project.toml` menunjuk ke berkas
   yang benar-benar ada.

Dipakai CI dan dapat dijalankan manual:

    python3 scripts/check-sample-vault.py [--vault DIR]

Keluar dengan kode 1 bila ada temuan.
"""

from __future__ import annotations

import argparse
import re
import sys
from pathlib import Path

CROCKFORD = set("0123456789ABCDEFGHJKMNPQRSTVWXYZ")
WIKILINK = re.compile(r"\[\[([^\[\]]+)\]\]")
FRONTMATTER_KEYS = re.compile(r"^([A-Za-z0-9_-]+)\s*:", re.MULTILINE)


class Findings:
    def __init__(self) -> None:
        self.errors: list[str] = []
        self.warnings: list[str] = []

    def error(self, where: Path | str, message: str) -> None:
        self.errors.append(f"{where}: {message}")

    def warn(self, where: Path | str, message: str) -> None:
        self.warnings.append(f"{where}: {message}")


def split_frontmatter(text: str) -> tuple[dict[str, str], str] | None:
    """Kembalikan (frontmatter datar, isi) atau None bila tidak ada blok."""
    if not text.startswith("---"):
        return None
    end = text.find("\n---", 3)
    if end == -1:
        return None
    block = text[3:end]
    body = text[end + 4 :]
    data: dict[str, str] = {}
    for line in block.splitlines():
        match = re.match(r"^([A-Za-z0-9_-]+)\s*:\s*(.*)$", line)
        if match:
            data[match.group(1)] = match.group(2).strip().strip("\"'")
    return data, body


def is_ulid(value: str) -> bool:
    return len(value) == 26 and all(ch in CROCKFORD for ch in value.upper())


def load_manuscript_order(project_toml: Path) -> list[str]:
    """Ambil entri `manuscript_order` dari TOML sederhana tanpa pustaka TOML."""
    if not project_toml.is_file():
        return []
    text = project_toml.read_text(encoding="utf-8")
    match = re.search(r"^manuscript_order\s*=\s*\[(.*?)\]", text, re.MULTILINE | re.DOTALL)
    if not match:
        return []
    return re.findall(r'"([^"]+)"', match.group(1))


def check(vault: Path) -> Findings:
    findings = Findings()
    md_files = sorted(vault.rglob("*.md"))
    if not md_files:
        findings.error(vault, "tidak ada berkas .md")
        return findings

    titles: dict[str, Path] = {}
    seen_ids: dict[str, Path] = {}
    bodies: list[tuple[Path, str]] = []

    # Tahap 1: kumpulkan frontmatter & id semua berkas.
    for path in md_files:
        rel = path.relative_to(vault)
        text = path.read_text(encoding="utf-8")
        parsed = split_frontmatter(text)
        if parsed is None:
            findings.error(rel, "tidak diawali blok frontmatter '---'")
            continue
        data, body = parsed

        title = data.get("title", "").strip()
        ident = data.get("id", "").strip()
        if not title:
            findings.error(rel, "frontmatter tanpa 'title'")
        else:
            if title.casefold() in titles:
                findings.warn(rel, f"judul '{title}' juga dipakai {titles[title.casefold()]}")
            titles[title.casefold()] = rel
        if not ident:
            findings.error(rel, "frontmatter tanpa 'id'")
        elif not is_ulid(ident):
            findings.error(rel, f"'id' bukan ULID 26 karakter: {ident!r}")
        elif ident in seen_ids:
            findings.error(rel, f"'id' duplikat dengan {seen_ids[ident]}: {ident}")
        else:
            seen_ids[ident] = rel

        bodies.append((rel, body))

    # Tahap 2: baru validasi wikilink, setelah semua judul terkumpul.
    for rel, body in bodies:
        for raw in WIKILINK.findall(body):
            target = raw.split("|", 1)[0].strip()
            if not target:
                findings.error(rel, f"wikilink kosong: [[{raw}]]")
            elif target.casefold() not in titles:
                findings.error(rel, f"wikilink menunjuk ke judul tak dikenal: [[{target}]]")

    for target in load_manuscript_order(vault / ".loom" / "project.toml"):
        if not (vault / "Manuscript" / target).is_file():
            findings.error(
                ".loom/project.toml",
                f"manuscript_order menunjuk berkas yang tidak ada: Manuscript/{target}",
            )

    return findings


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--vault",
        type=Path,
        default=Path(__file__).resolve().parent.parent / "examples" / "sample-vault",
        help="folder vault yang diperiksa (default: examples/sample-vault)",
    )
    args = parser.parse_args()

    vault: Path = args.vault
    if not vault.is_dir():
        print(f"ERROR: vault tidak ditemukan: {vault}", file=sys.stderr)
        return 1

    findings = check(vault)
    for message in findings.warnings:
        print(f"WARN  {message}")
    for message in findings.errors:
        print(f"ERROR {message}")

    total_md = len(list(vault.rglob("*.md")))
    status = "OK" if not findings.errors else "GAGAL"
    print(
        f"{status}: {total_md} berkas .md, "
        f"{len(findings.errors)} error, {len(findings.warnings)} peringatan"
    )
    return 1 if findings.errors else 0


if __name__ == "__main__":
    sys.exit(main())
