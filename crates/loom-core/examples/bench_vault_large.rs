//! Generator vault besar + benchmark untuk `loom-core` (headless, tanpa GTK).
//!
//! Menjawab item rencana `3.4` di `docs/IMPROVEMENT_PLAN.md`: mengukur apakah
//! klaim performa di PRD §7 masuk akal pada vault besar, dan menemukan titik
//! lambat sebelum pengguna menemukannya.
//!
//! ```bash
//! # Ukur vault sintetis 1.000 berkas .md (500 manuskrip + 500 worldbuilding)
//! cargo run --release -p loom-core --example bench_vault_large
//!
//! # Ukur vault nyata (mis. contoh atau naskahmu sendiri)
//! cargo run --release -p loom-core --example bench_vault_large -- --vault ~/Novel
//!
//! # Ukuran lain + simpan hasil mentah
//! cargo run --release -p loom-core --example bench_vault_large -- \
//!     --scenes 2000 --lore 1000 --json /tmp/loom-bench.json
//!
//! # Setelah build, jalankan binary-nya langsung (bebas masalah `--`)
//! cargo build --release -p loom-core --example bench_vault_large
//! ./target/release/examples/bench_vault_large --scenes 2000 --lore 1000
//! ```
//!
//! **Penting:** `--` wajib ada sebelum opsi benchmark. Semua di kirinya milik
//! Cargo, semua di kanannya milik program ini. Tanpa `--`, Cargo akan protes
//! `unexpected argument '--scenes' found`.
//!
//! Yang diukur (semua pada jalur kode yang benar-benar dipakai aplikasi):
//!
//! | Metrik | Jalur kode |
//! | :--- | :--- |
//! | Parse + hitung kata per berkas | `parse_document` + `TextStats::compute` |
//! | Buka vault dingin (scan + parse + sort) | `Vault::open` (tanpa indeks) |
//! | Rebuild indeks SQLite | `VaultIndex::rebuild_all` |
//! | Buka vault lengkap (yang dilakukan aplikasi saat start) | `Vault::open` pada DB yang sudah ada |
//! | Quick search | `Vault::quick_search` |
//! | Hover preview | `Vault::resolve_hover_preview` |
//! | Backlinks | `Vault::backlinks_for_path` |
//!
//! Catatan: benchmark ini **tidak** mengukur UI/scroll editor — itu butuh GTK
//! dan dilakukan manual (lihat `docs/screenshots/README.md`).

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use loom_core::{parse_document, read_text_file, TextStats, Vault, VaultIndex, VaultSection};
use ulid::Ulid;

/// Jumlah kata kira-kira per adegan (PRD §7 menyebut novel 150.000+ kata).
const WORDS_PER_SCENE: usize = 750;
const PARAGRAPH_WORDS: usize = 60;

struct Args {
    vault: Option<PathBuf>,
    scenes: usize,
    lore: usize,
    chapters: usize,
    seed_dir: Option<PathBuf>,
    json_out: Option<PathBuf>,
    iterations: usize,
}

impl Default for Args {
    fn default() -> Self {
        Self {
            vault: None,
            scenes: 500,
            lore: 500,
            chapters: 25,
            seed_dir: None,
            json_out: None,
            iterations: 100,
        }
    }
}

fn parse_args() -> Args {
    let mut args = Args::default();
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        let mut value = |flag: &str| {
            it.next()
                .unwrap_or_else(|| panic!("{flag} membutuhkan nilai"))
        };
        match flag.as_str() {
            "--vault" => args.vault = Some(PathBuf::from(value(&flag))),
            "--scenes" => args.scenes = value(&flag).parse().expect("--scenes harus angka"),
            "--lore" => args.lore = value(&flag).parse().expect("--lore harus angka"),
            "--chapters" => args.chapters = value(&flag).parse().expect("--chapters harus angka"),
            "--seed-dir" => args.seed_dir = Some(PathBuf::from(value(&flag))),
            "--json" => args.json_out = Some(PathBuf::from(value(&flag))),
            "--iterations" => args.iterations = value(&flag).parse().expect("--iterations harus angka"),
            "--help" | "-h" => {
                println!("{}", HELP);
                std::process::exit(0);
            }
            other => {
                eprintln!("argumen tidak dikenal: {other}\n\n{HELP}");
                std::process::exit(2);
            }
        }
    }
    args
}

const HELP: &str = "Penggunaan: bench_vault_large [opsi]

  --vault <DIR>      Ukur vault yang sudah ada (melewati pembuatan vault sintetis)
  --scenes <N>       Jumlah adegan manuskrip sintetis (default 500)
  --lore <N>         Jumlah catatan worldbuilding sintetis (default 500)
  --chapters <N>     Jumlah bab (default 25)
  --seed-dir <DIR>   Simpan vault sintetis di sini, bukan di direktori sementara
  --iterations <N>   Iterasi untuk metrik kueri (default 100)
  --json <FILE>      Tulis hasil sebagai JSON
  -h, --help         Tampilkan bantuan ini";

fn main() {
    let args = parse_args();

    let mut temp_guard = None;
    let vault_path = match &args.vault {
        Some(path) => {
            assert!(
                path.join(".loom").is_dir() || path.join("Manuscript").is_dir(),
                "{} tampaknya bukan vault Loom (tidak ada .loom/ atau Manuscript/)",
                path.display()
            );
            path.clone()
        }
        None => {
            let dir = match &args.seed_dir {
                Some(dir) => {
                    fs::create_dir_all(dir).expect("gagal membuat --seed-dir");
                    dir.clone()
                }
                None => {
                    let dir = std::env::temp_dir().join(format!("loom-bench-{}", Ulid::new()));
                    fs::create_dir_all(&dir).expect("gagal membuat direktori sementara");
                    temp_guard = Some(dir.clone());
                    dir
                }
            };
            let generated = generate_vault(&dir, args.scenes, args.lore, args.chapters);
            report_generation(&generated);
            dir
        }
    };

    let results = run_benchmarks(&vault_path, args.iterations);
    print_report(&vault_path, &results);

    if let Some(out) = &args.json_out {
        if let Err(err) = fs::write(out, to_json(&vault_path, &results)) {
            eprintln!("gagal menulis JSON ke {}: {err}", out.display());
        } else {
            println!("\nHasil JSON ditulis ke {}", out.display());
        }
    }

    if let Some(dir) = temp_guard {
        let _ = fs::remove_dir_all(&dir);
    }
}

// ---------------------------------------------------------------- generator

struct Generated {
    scenes: usize,
    lore: usize,
    md_files: usize,
    words: usize,
    elapsed: Duration,
}

const LORE_GROUPS: [&str; 4] = [
    "Worldbuilding/Characters",
    "Worldbuilding/Locations",
    "Worldbuilding/Lore",
    "Worldbuilding/Factions",
];

fn generate_vault(root: &Path, scenes: usize, lore: usize, chapters: usize) -> Generated {
    let started = Instant::now();
    let chapters = chapters.max(1);

    // Struktur minimal yang dibutuhkan ProjectConfig::load / Vault::open.
    fs::create_dir_all(root.join(".loom")).expect("gagal membuat .loom");
    fs::write(
        root.join(".loom/project.toml"),
        format!(
            "[book]\ntitle = \"Benchmark Vault\"\nsubtitle = \"Sintetis\"\nauthor = \"loom bench\"\nlanguage = \"id\"\n\n[targets]\ndaily_words = 1000\nmanuscript_words = {}\n",
            scenes * WORDS_PER_SCENE
        ),
    )
    .expect("gagal menulis project.toml");

    // Daftar judul catatan worldbuilding untuk dirujuk sebagai [[WikiLink]],
    // supaya indeks benar-benar memuat relasi, bukan tabel kosong.
    let lore_titles: Vec<String> = (0..lore).map(|i| format!("Catatan {i:04}")).collect();

    let mut words = 0usize;
    let mut md_files = 0usize;

    for index in 0..scenes {
        let chapter = index % chapters + 1;
        let chapter_dir = root.join(format!("Manuscript/Bab-{chapter:02}"));
        fs::create_dir_all(&chapter_dir).expect("gagal membuat folder bab");
        let title = format!("Adegan {index:05}");
        // Setiap adegan merujuk 2 catatan lore agar indeks memuat backlink nyata.
        let links = if lore_titles.is_empty() {
            String::new()
        } else {
            (0..2)
                .map(|k| {
                    let target = &lore_titles[(index * 2 + k) % lore_titles.len()];
                    format!("[[{target}]]")
                })
                .collect::<Vec<_>>()
                .join(" ")
        };

        let body = scene_body(&title, &links, WORDS_PER_SCENE);
        let path = chapter_dir.join(format!("{index:05}-adegan.md"));
        fs::write(&path, &body).expect("gagal menulis adegan");
        words += body.split_whitespace().count();
        md_files += 1;
    }

    for index in 0..lore {
        let dir_path = root.join(LORE_GROUPS[index % LORE_GROUPS.len()]);
        fs::create_dir_all(&dir_path).expect("gagal membuat folder worldbuilding");
        let title = lore_titles[index].clone();
        let related = if lore_titles.len() > 1 {
            lore_titles[(index + 1) % lore_titles.len()].clone()
        } else {
            String::new()
        };
        let body = lore_body(&title, &related);
        fs::write(dir_path.join(format!("catatan-{index:05}.md")), &body)
            .expect("gagal menulis catatan lore");
        words += body.split_whitespace().count();
        md_files += 1;
    }

    Generated {
        scenes,
        lore,
        md_files,
        words,
        elapsed: started.elapsed(),
    }
}

fn scene_body(title: &str, links: &str, target_words: usize) -> String {
    let mut out = format!(
        "---\nid: {}\ntitle: {title}\nstatus: first-draft\npov: Tokoh Utama\nsynopsis: Adegan sintetis untuk benchmark.\ntags:\n  - bench\n---\n\n# {title}\n\n",
        Ulid::new()
    );

    let paragraph = "Kabut turun perlahan di atas dermaga dan lentera merah berayun \
        di tiang-tiang kayu sementara suara ombak memecah keheningan pagi yang panjang \
        dan dingin tanpa jeda.";
    let filler = paragraph.split_whitespace().count();
    let mut written = 0usize;
    let mut i = 0usize;
    while written < target_words {
        if i % 5 == 0 && !links.is_empty() {
            out.push_str(&format!("Mereka membicarakan {links}. "));
            written += 3;
        }
        out.push_str(paragraph);
        out.push(' ');
        written += filler;
        i += 1;
    }
    out.push('\n');
    out
}

fn lore_body(title: &str, related: &str) -> String {
    let mut out = format!(
        "---\nid: {}\ntitle: {title}\nsynopsis: Catatan worldbuilding sintetis.\nperan: Pendukung\n---\n\n# {title}\n\n",
        Ulid::new()
    );
    for _ in 0..PARAGRAPH_WORDS / 20 {
        out.push_str(
            "Catatan ini menautkan nama, tempat, dan peristiwa yang saling berhubungan \
             dalam dunia cerita.\n\n",
        );
    }
    if !related.is_empty() {
        out.push_str(&format!("Lihat juga [[{related}]].\n"));
    }
    out
}

// ------------------------------------------------------------- pengukuran

#[derive(Debug, Clone)]
struct Measurement {
    label: &'static str,
    value: Duration,
    per_unit: Option<(usize, &'static str)>,
}

struct Results {
    parse_per_file: Measurement,
    cold_open: Measurement,
    index_rebuild: Measurement,
    warm_open: Measurement,
    quick_search: Measurement,
    hover_preview: Measurement,
    backlinks: Measurement,
    manuscript_chapters: Measurement,
    md_files: usize,
    words: usize,
    entries: usize,
    lore_entries: usize,
}

fn time_it<T>(mut f: impl FnMut() -> T) -> (Duration, T) {
    let started = Instant::now();
    let value = f();
    (started.elapsed(), value)
}

fn run_benchmarks(vault_path: &Path, iterations: usize) -> Results {
    // Kumpulkan berkas .md lebih dulu (walk manual, sama seperti scanner vault).
    let mut md_files: Vec<PathBuf> = Vec::new();
    collect_markdown(vault_path, &mut md_files);
    md_files.sort();

    // 1. Parse + statistik per berkas — jalur `apply_parsed_metadata`.
    let (parse_elapsed, parsed) = time_it(|| {
        let mut words = 0usize;
        for path in &md_files {
            if let Ok(raw) = read_text_file(path) {
                let _doc = parse_document(&raw);
                words += TextStats::compute(&raw).words;
            }
        }
        words
    });

    // 2. Indeks SQLite dibangun ulang dari nol (hapus DB agar benar-benar dingin).
    let db_dir = vault_path.join(".loom");
    let _ = fs::remove_file(db_dir.join("index.db"));
    let _ = fs::remove_file(db_dir.join("index.db-wal"));
    let _ = fs::remove_file(db_dir.join("index.db-shm"));

    let (cold_elapsed, cold_vault) = time_it(|| Vault::open(vault_path).expect("gagal membuka vault"));
    let entries = cold_vault.entries.len();
    let lore_entries = cold_vault
        .entries
        .iter()
        .filter(|e| e.section == VaultSection::Worldbuilding)
        .count();
    let words = parsed;

    // 3. Rebuild indeks eksplisit (dipanggil ulang pada Vault yang sudah terbaca).
    let (rebuild_elapsed, _) = time_it(|| {
        let index = VaultIndex::open(vault_path).expect("gagal membuka indeks");
        index
            .rebuild_all(&cold_vault.entries)
            .expect("gagal rebuild indeks");
    });

    // 4. Buka "hangat": DB sudah ada, harus lebih cepat daripada cold open.
    let (warm_elapsed, warm_vault) = time_it(|| Vault::open(vault_path).expect("gagal membuka vault"));

    // 5. Kueri yang dijalankan UI saat mengetik.
    let iterations = iterations.max(1);
    let (search_elapsed, _) = time_it(|| {
        for i in 0..iterations {
            let _ = warm_vault.quick_search(&format!("Adegan {}", i % 100), 14);
        }
    });
    let (hover_elapsed, _) = time_it(|| {
        for i in 0..iterations {
            let _ = warm_vault.resolve_hover_preview(&format!("Adegan {}", i % 100));
        }
    });

    let manuscript_paths: Vec<PathBuf> = warm_vault
        .entries
        .iter()
        .filter(|e| e.section == VaultSection::Manuscript)
        .map(|e| e.path.clone())
        .collect();
    let (backlink_elapsed, _) = time_it(|| {
        for path in manuscript_paths.iter().take(iterations) {
            let _ = warm_vault.backlinks_for_path(path);
        }
    });
    let backlink_n = manuscript_paths.len().min(iterations).max(1);

    // Metrik khusus UI. `App::vault_stats_line()` dan `App::binder_project_subtitle()`
    // berada di dalam `#[watch]` pada `view!`, jadi keduanya dipanggil ulang pada
    // **setiap update UI**, bukan sekali saat vault dibuka. Masing-masing
    // memanggil `vault.manuscript_chapters()`, yang membaca direktori
    // `Manuscript/` dari disk (`fs::read_dir`) setiap kali dipanggil. Angka per
    // panggilan di bawah ini karena itu menentukan biaya tiap repaint jendela.
    let (chapters_elapsed, _) = time_it(|| {
        for _ in 0..iterations {
            let _ = warm_vault.manuscript_chapters();
        }
    });

    Results {
        parse_per_file: Measurement {
            label: "Parse + hitung kata (semua berkas)",
            value: parse_elapsed,
            per_unit: Some((md_files.len(), "berkas")),
        },
        cold_open: Measurement {
            label: "Buka vault dingin (scan + parse + indeks)",
            value: cold_elapsed,
            per_unit: None,
        },
        index_rebuild: Measurement {
            label: "Rebuild indeks SQLite",
            value: rebuild_elapsed,
            per_unit: Some((entries.max(1), "entri")),
        },
        warm_open: Measurement {
            label: "Buka vault hangat (indeks sudah ada)",
            value: warm_elapsed,
            per_unit: None,
        },
        quick_search: Measurement {
            label: "Quick search",
            value: search_elapsed,
            per_unit: Some((iterations, "kueri")),
        },
        hover_preview: Measurement {
            label: "Hover preview",
            value: hover_elapsed,
            per_unit: Some((iterations, "kueri")),
        },
        backlinks: Measurement {
            label: "Backlinks per adegan",
            value: backlink_elapsed,
            per_unit: Some((backlink_n, "adegan")),
        },
        manuscript_chapters: Measurement {
            label: "manuscript_chapters() per panggilan (read_dir)",
            value: chapters_elapsed,
            per_unit: Some((iterations, "panggilan")),
        },
        md_files: md_files.len(),
        words,
        entries,
        lore_entries,
    }
}

fn collect_markdown(root: &Path, out: &mut Vec<PathBuf>) {
    let Ok(read) = fs::read_dir(root) else { return };
    for item in read.flatten() {
        let path = item.path();
        let name = item.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            collect_markdown(&path, out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e == "md")
        {
            out.push(path);
        }
    }
}

// ------------------------------------------------------------------ laporan

fn report_generation(gen: &Generated) {
    println!(
        "Vault sintetis dibuat: {} berkas .md ({} adegan / {} catatan lore), ~{} kata, dalam {:.2}s",
        gen.md_files,
        gen.scenes,
        gen.lore,
        gen.words,
        gen.elapsed.as_secs_f64()
    );
    println!();
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn print_report(vault_path: &Path, r: &Results) {
    println!("Vault : {}", vault_path.display());
    println!(
        "Isi   : {} berkas .md, {} entri ({} manuskrip / {} worldbuilding), ~{} kata",
        r.md_files,
        r.entries,
        r.entries.saturating_sub(r.lore_entries),
        r.lore_entries,
        r.words
    );
    println!();
    println!("{:<44} {:>12} {:>16}", "Metrik", "Total", "Per unit");
    println!("{}", "-".repeat(74));

    for m in [
        &r.parse_per_file,
        &r.cold_open,
        &r.index_rebuild,
        &r.warm_open,
        &r.quick_search,
        &r.hover_preview,
        &r.backlinks,
        &r.manuscript_chapters,
    ] {
        let per_unit = match m.per_unit {
            Some((n, unit)) if n > 0 => {
                format!("{:.3} ms/{}", ms(m.value) / n as f64, unit)
            }
            _ => String::from("-"),
        };
        println!(
            "{:<44} {:>9.1} ms {:>16}",
            m.label,
            ms(m.value),
            per_unit
        );
    }

    println!();
    // Bandingkan dengan klaim PRD §7 secara eksplisit, supaya tidak ada
    // klaim performa yang lolos tanpa diukur.
    let cold = ms(r.cold_open.value);
    let verdict = if cold < 500.0 {
        "MASUK AKAL (< 500 ms untuk vault sebesar ini di mesin ini)"
    } else {
        "PERLU DIPERIKSA (cold start > 500 ms; lihat catatan di bawah)"
    };
    println!("Klaim PRD §7 (cold start < 0,5 dtk): {verdict}");
    println!(
        "  Catatan: angka di atas adalah waktu baca vault (scan + parse + indeks),\n\
         \x20          bukan waktu tampil pertama jendela GTK. Bandingkan antar mesin\n\
         \x20          dan antar ukuran vault, bukan angka absolutnya."
    );
}

/// Escape seperlunya agar path (yang bisa memuat tanda kutip, garis miring
/// terbalik, atau karakter kontrol) tidak menghasilkan JSON yang rusak.
fn json_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn to_json(vault_path: &Path, r: &Results) -> String {
    fn metric(x: &Measurement) -> String {
        let (count, unit, per_unit_ms) = match x.per_unit {
            Some((n, u)) => (
                n.to_string(),
                u.to_string(),
                format!("{:.4}", ms(x.value) / n.max(1) as f64),
            ),
            None => ("null".to_string(), String::new(), "null".to_string()),
        };
        format!(
            "{{\"label\":\"{}\",\"total_ms\":{:.3},\"count\":{},\"unit\":\"{}\",\"per_unit_ms\":{}}}",
            json_escape(x.label),
            ms(x.value),
            count,
            json_escape(&unit),
            per_unit_ms
        )
    }

    let metrics = [
        metric(&r.parse_per_file),
        metric(&r.cold_open),
        metric(&r.index_rebuild),
        metric(&r.warm_open),
        metric(&r.quick_search),
        metric(&r.hover_preview),
        metric(&r.backlinks),
        metric(&r.manuscript_chapters),
    ]
    .join(",");

    format!(
        "{{\"vault\":\"{}\",\"files\":{},\"entries\":{},\"worldbuilding_entries\":{},\"words\":{},\"metrics\":[{}]}}",
        json_escape(&vault_path.display().to_string()),
        r.md_files,
        r.entries,
        r.lore_entries,
        r.words,
        metrics
    )
}
