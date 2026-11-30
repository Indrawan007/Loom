use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{LoomError, Result};
use crate::project::LOOM_DIR_NAME;
use crate::stats::TextStats;
use crate::storage::{read_text_file, write_atomic};
use crate::time_util::now_utc_pair;

const SNAPSHOTS_DIR: &str = "snapshots";
const MANIFEST_FILE: &str = "manifest.toml";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotRecord {
    pub id: String,
    pub created_at: String,
    pub label: String,
    pub words: usize,
    pub file_name: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct SnapshotManifest {
    #[serde(default)]
    snapshots: Vec<SnapshotRecord>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SnapshotDiffSummary {
    /// Current words minus snapshot words (`snapshot.words as isize - current.words as isize`).
    pub word_delta: isize,
    pub lines_only_in_snapshot: usize,
    pub lines_only_in_current: usize,
}

/// Sanitizes a ULID or relative path into a safe directory name inside `.loom/snapshots/`.
pub fn sanitize_doc_key(raw_key: &str) -> String {
    let cleaned: String = raw_key
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "dokumen".to_string()
    } else {
        cleaned
    }
}

fn doc_snapshot_dir(vault_root: &Path, doc_key: &str) -> PathBuf {
    vault_root
        .join(LOOM_DIR_NAME)
        .join(SNAPSHOTS_DIR)
        .join(sanitize_doc_key(doc_key))
}

fn load_manifest(dir: &Path) -> Result<SnapshotManifest> {
    let manifest_path = dir.join(MANIFEST_FILE);
    if !manifest_path.is_file() {
        return Ok(SnapshotManifest::default());
    }
    let raw = read_text_file(&manifest_path)?;
    Ok(toml::from_str(&raw)?)
}

fn save_manifest(dir: &Path, manifest: &SnapshotManifest) -> Result<()> {
    let manifest_path = dir.join(MANIFEST_FILE);
    let raw = toml::to_string_pretty(manifest)?;
    write_atomic(&manifest_path, &raw)
}

/// Creates a point-in-time local snapshot of `content` for `doc_key`.
pub fn create_snapshot(
    vault_root: &Path,
    doc_key: &str,
    content: &str,
    label: impl Into<String>,
) -> Result<SnapshotRecord> {
    let dir = doc_snapshot_dir(vault_root, doc_key);
    fs::create_dir_all(&dir).map_err(|source| LoomError::Io {
        path: dir.clone(),
        source,
    })?;

    let (compact_ts, display_ts) = now_utc_pair();
    let short_ulid = &ulid::Ulid::new().to_string()[20..];
    let id = format!("{compact_ts}-{short_ulid}");
    let file_name = format!("{id}.md");
    let snap_path = dir.join(&file_name);

    write_atomic(&snap_path, content)?;

    let stats = TextStats::compute(content);
    let label_str = label.into();
    let clean_label = if label_str.trim().is_empty() {
        "Snapshot Manual".to_string()
    } else {
        label_str.trim().to_string()
    };

    let record = SnapshotRecord {
        id,
        created_at: display_ts,
        label: clean_label,
        words: stats.words,
        file_name,
    };

    let mut manifest = load_manifest(&dir)?;
    manifest.snapshots.insert(0, record.clone());
    save_manifest(&dir, &manifest)?;

    Ok(record)
}

/// Lists all snapshots for `doc_key` in newest-first order.
pub fn list_snapshots(vault_root: &Path, doc_key: &str) -> Result<Vec<SnapshotRecord>> {
    let dir = doc_snapshot_dir(vault_root, doc_key);
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let manifest = load_manifest(&dir)?;
    Ok(manifest
        .snapshots
        .into_iter()
        .filter(|rec| dir.join(&rec.file_name).is_file())
        .collect())
}

/// Reads the raw Markdown stored in a specific snapshot.
pub fn read_snapshot_content(
    vault_root: &Path,
    doc_key: &str,
    snapshot_id: &str,
) -> Result<String> {
    let dir = doc_snapshot_dir(vault_root, doc_key);
    let manifest = load_manifest(&dir)?;
    let rec = manifest
        .snapshots
        .iter()
        .find(|s| s.id == snapshot_id)
        .ok_or_else(|| LoomError::Io {
            path: dir.join(format!("{snapshot_id}.md")),
            source: std::io::Error::new(std::io::ErrorKind::NotFound, "Snapshot tidak ditemukan"),
        })?;
    read_text_file(&dir.join(&rec.file_name))
}

/// Restores `snapshot_id` onto `target_doc_path` after automatically capturing a safety backup
/// snapshot of `current_content`. Returns the restored document content.
pub fn restore_snapshot(
    vault_root: &Path,
    doc_key: &str,
    snapshot_id: &str,
    target_doc_path: &Path,
    current_content: &str,
) -> Result<String> {
    let snap_content = read_snapshot_content(vault_root, doc_key, snapshot_id)?;

    // Safety net: only capture backup if current text differs from the target snapshot.
    if snap_content != current_content {
        let _ = create_snapshot(
            vault_root,
            doc_key,
            current_content,
            "Auto-backup sebelum Restore",
        )?;
    }

    write_atomic(target_doc_path, &snap_content)?;
    Ok(snap_content)
}

/// Computes a lightweight diff summary comparing `current_content` against `snapshot_content`.
pub fn summarize_diff(current_content: &str, snapshot_content: &str) -> SnapshotDiffSummary {
    let current_words = TextStats::compute(current_content).words as isize;
    let snap_words = TextStats::compute(snapshot_content).words as isize;

    let current_lines: HashSet<&str> = current_content
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let snap_lines: HashSet<&str> = snapshot_content
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();

    let lines_only_in_snapshot = snap_lines.difference(&current_lines).count();
    let lines_only_in_current = current_lines.difference(&snap_lines).count();

    SnapshotDiffSummary {
        word_delta: snap_words - current_words,
        lines_only_in_snapshot,
        lines_only_in_current,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_lists_diffs_and_restores_snapshots_with_auto_backup() {
        let dir = tempfile::tempdir().expect("tempdir");
        let scene_path = dir.path().join("Manuscript/Bab-01/01-awal.md");
        let v1 = "# Adegan Awal\n\nKalimat versi pertama yang tenang.\n";
        let v2 = "# Adegan Awal\n\nKalimat versi kedua yang jauh lebih panjang dan menegangkan sekali.\n";

        write_atomic(&scene_path, v1).expect("write v1");
        let snap1 = create_snapshot(dir.path(), "01JCZ-TEST", v1, "Draf V1").expect("snap v1");
        assert_eq!(snap1.label, "Draf V1");

        write_atomic(&scene_path, v2).expect("write v2");
        let diff = summarize_diff(v2, v1);
        assert!(diff.word_delta < 0);

        let restored = restore_snapshot(dir.path(), "01JCZ-TEST", &snap1.id, &scene_path, v2)
            .expect("restore v1");
        assert_eq!(restored, v1);

        // Verify auto-backup snapshot was created automatically!
        let all = list_snapshots(dir.path(), "01JCZ-TEST").expect("list");
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].label, "Auto-backup sebelum Restore");
    }
}
