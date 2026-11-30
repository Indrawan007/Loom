use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{LoomError, Result};
use crate::project::LOOM_DIR_NAME;
use crate::storage::{read_text_file, write_atomic};
use crate::time_util::now_utc_pair;

const TRASH_DIR: &str = "trash";
const TRASH_MANIFEST: &str = "manifest.toml";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrashRecord {
    pub id: String,
    pub title: String,
    pub original_rel_path: String,
    pub deleted_at: String,
    pub stored_file_name: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct TrashManifest {
    #[serde(default)]
    items: Vec<TrashRecord>,
}

fn trash_dir(vault_root: &Path) -> PathBuf {
    vault_root.join(LOOM_DIR_NAME).join(TRASH_DIR)
}

fn load_manifest(dir: &Path) -> Result<TrashManifest> {
    let path = dir.join(TRASH_MANIFEST);
    if !path.is_file() {
        return Ok(TrashManifest::default());
    }
    let raw = read_text_file(&path)?;
    Ok(toml::from_str(&raw)?)
}

fn save_manifest(dir: &Path, manifest: &TrashManifest) -> Result<()> {
    let path = dir.join(TRASH_MANIFEST);
    let serialized = toml::to_string_pretty(manifest)?;
    write_atomic(&path, &serialized)
}

/// Soft-deletes `file_path` by moving it into `.loom/trash/` and recording its original path.
pub fn move_file_to_trash(
    vault_root: &Path,
    file_path: &Path,
    display_title: &str,
) -> Result<TrashRecord> {
    let dir = trash_dir(vault_root);
    fs::create_dir_all(&dir).map_err(|source| LoomError::Io {
        path: dir.clone(),
        source,
    })?;

    // Read the manifest before moving anything so a malformed manifest cannot orphan a file.
    let mut manifest = load_manifest(&dir)?;
    let rel_path = file_path
        .strip_prefix(vault_root)
        .unwrap_or(file_path)
        .to_string_lossy()
        .replace('\\', "/");

    let (compact_ts, display_ts) = now_utc_pair();
    let short_id = &ulid::Ulid::new().to_string()[20..];
    let id = format!("{compact_ts}-{short_id}");

    let orig_name = file_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("berkas.md");
    let stored_file_name = format!("{id}-{orig_name}");
    let dest = dir.join(&stored_file_name);

    // Move atomically if on the same filesystem, falling back to copy + remove.
    if fs::rename(file_path, &dest).is_err() {
        let content = read_text_file(file_path)?;
        write_atomic(&dest, &content)?;
        fs::remove_file(file_path).map_err(|source| LoomError::Io {
            path: file_path.to_path_buf(),
            source,
        })?;
    }

    let record = TrashRecord {
        id,
        title: display_title.to_string(),
        original_rel_path: rel_path,
        deleted_at: display_ts,
        stored_file_name,
    };

    manifest.items.insert(0, record.clone());
    if let Err(err) = save_manifest(&dir, &manifest) {
        // Best effort rollback: never silently leave a file outside the manifest.
        if let Err(source) = fs::rename(&dest, file_path) {
            return Err(LoomError::Io { path: dest, source });
        }
        return Err(err);
    }

    Ok(record)
}

/// Lists all soft-deleted documents currently inside `.loom/trash/` (newest first).
pub fn list_trashed_files(vault_root: &Path) -> Result<Vec<TrashRecord>> {
    let dir = trash_dir(vault_root);
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let manifest = load_manifest(&dir)?;
    Ok(manifest
        .items
        .into_iter()
        .filter(|item| dir.join(&item.stored_file_name).is_file())
        .collect())
}

/// Permanently deletes one item from Loom's Trash. This cannot be undone.
pub fn permanently_delete_trashed_file(vault_root: &Path, trash_id: &str) -> Result<()> {
    let dir = trash_dir(vault_root);
    let mut manifest = load_manifest(&dir)?;
    let index = manifest.items.iter().position(|item| item.id == trash_id)
        .ok_or_else(|| LoomError::Io {
            path: dir.clone(),
            source: std::io::Error::new(std::io::ErrorKind::NotFound, "Item Trash tidak ditemukan"),
        })?;
    let filename = Path::new(&manifest.items[index].stored_file_name);
    if filename.components().count() != 1
        || !matches!(filename.components().next(), Some(std::path::Component::Normal(_)))
    {
        return Err(LoomError::InvalidVaultPath(dir.join(filename)));
    }
    let path = dir.join(filename);
    fs::remove_file(&path).map_err(|source| LoomError::Io { path, source })?;
    manifest.items.remove(index);
    // A failure here leaves only a stale manifest entry; the deleted file is already gone.
    save_manifest(&dir, &manifest)
}

/// Restore only paths inside the vault, keeping the Trash copy until the manifest commits.
pub fn restore_trashed_file(vault_root: &Path, trash_id: &str) -> Result<PathBuf> {
    restore_with_manifest_saver(vault_root, trash_id, save_manifest)
}

fn reject_symlink_components(root: &Path, relative: &Path) -> Result<()> {
    let mut current = root.to_path_buf();
    for component in relative.components() {
        if !matches!(component, std::path::Component::Normal(_)) {
            return Err(LoomError::InvalidVaultPath(root.join(relative)));
        }
        current.push(component);
        match fs::symlink_metadata(&current) {
            Ok(meta) if meta.file_type().is_symlink() => return Err(LoomError::InvalidVaultPath(current)),
            Ok(_) => {},
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {},
            Err(source) => return Err(LoomError::Io { path: current, source }),
        }
    }
    Ok(())
}

fn restore_with_manifest_saver(
    vault_root: &Path,
    trash_id: &str,
    save: impl FnOnce(&Path, &TrashManifest) -> Result<()>,
) -> Result<PathBuf> {
    let dir = trash_dir(vault_root);
    reject_symlink_components(vault_root, Path::new(".loom/trash"))?;
    let mut manifest = load_manifest(&dir)?;
    let idx = manifest.items.iter().position(|item| item.id == trash_id)
        .ok_or_else(|| LoomError::Io { path: dir.clone(), source: std::io::Error::new(std::io::ErrorKind::NotFound, "Item Trash tidak ditemukan") })?;
    let record = &manifest.items[idx];
    let stored = Path::new(&record.stored_file_name);
    let relative = Path::new(&record.original_rel_path);
    if stored.components().count() != 1 || !matches!(stored.components().next(), Some(std::path::Component::Normal(_)))
        || relative.components().count() < 2
        || !matches!(relative.components().next(), Some(std::path::Component::Normal(name)) if name == "Manuscript" || name == "Worldbuilding") {
        return Err(LoomError::InvalidVaultPath(relative.to_path_buf()));
    }
    reject_symlink_components(&dir, stored)?;
    reject_symlink_components(vault_root, relative)?;
    let stored_path = dir.join(stored);
    let desired = vault_root.join(relative);
    let final_dest = resolve_non_colliding_path(&desired);
    if let Some(parent) = final_dest.parent() {
        fs::create_dir_all(parent).map_err(|source| LoomError::Io { path: parent.to_path_buf(), source })?;
    }
    // create_new avoids overwriting an existing file even if it appeared after collision detection.
    let bytes = fs::read(&stored_path).map_err(|source| LoomError::Io { path: stored_path.clone(), source })?;
    let mut output = fs::OpenOptions::new().write(true).create_new(true).open(&final_dest)
        .map_err(|source| LoomError::Io { path: final_dest.clone(), source })?;
    if let Err(source) = output.write_all(&bytes).and_then(|_| output.sync_all()) {
        drop(output);
        let _ = fs::remove_file(&final_dest);
        return Err(LoomError::Io { path: final_dest, source });
    }
    drop(output);
    manifest.items.remove(idx);
    if let Err(err) = save(&dir, &manifest) {
        if let Err(source) = fs::remove_file(&final_dest) {
            return Err(LoomError::Io { path: final_dest, source });
        }
        return Err(err);
    }
    // A cleanup failure leaves a harmless extra copy rather than losing the restored document.
    let _ = fs::remove_file(&stored_path);
    Ok(final_dest)
}

fn resolve_non_colliding_path(desired: &Path) -> PathBuf {
    if !desired.exists() {
        return desired.to_path_buf();
    }
    let parent = desired.parent().unwrap_or_else(|| Path::new("."));
    let stem = desired
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("dipulihkan");
    let ext = desired
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("md");

    for suffix in 2..1000 {
        let candidate = parent.join(format!("{stem}-pulih-{suffix}.{ext}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    parent.join(format!("{stem}-{}.{ext}", ulid::Ulid::new()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permanently_deletes_only_selected_item() {
        let dir = tempfile::tempdir().expect("tempdir");
        let a = dir.path().join("Manuscript/Bab-01/a.md");
        let b = dir.path().join("Manuscript/Bab-01/b.md");
        write_atomic(&a, "first").unwrap();
        write_atomic(&b, "second").unwrap();
        let first = move_file_to_trash(dir.path(), &a, "first").unwrap();
        let second = move_file_to_trash(dir.path(), &b, "second").unwrap();
        assert!(permanently_delete_trashed_file(dir.path(), "unknown").is_err());
        permanently_delete_trashed_file(dir.path(), &first.id).unwrap();
        assert!(!trash_dir(dir.path()).join(&first.stored_file_name).exists());
        assert!(restore_trashed_file(dir.path(), &first.id).is_err());
        assert_eq!(list_trashed_files(dir.path()).unwrap().len(), 1);
        assert_eq!(restore_trashed_file(dir.path(), &second.id).unwrap(), b);
    }

    #[test]
    fn permanent_delete_rejects_manifest_path_traversal() {
        let dir = tempfile::tempdir().unwrap();
        let outside = dir.path().join("outside.md");
        write_atomic(&outside, "protected").unwrap();
        let trash = trash_dir(dir.path());
        fs::create_dir_all(&trash).unwrap();
        let manifest = TrashManifest { items: vec![TrashRecord {
            id: "bad".into(), title: "bad".into(), original_rel_path: "x".into(),
            deleted_at: "".into(), stored_file_name: "../../outside.md".into(),
        }] };
        save_manifest(&trash, &manifest).unwrap();
        assert!(permanently_delete_trashed_file(dir.path(), "bad").is_err());
        assert!(outside.exists());
    }

    #[test]
    fn restore_rejects_untrusted_paths_and_rolls_back_manifest_failure() {
        let tmp = tempfile::tempdir().unwrap();
        let scene = tmp.path().join("Manuscript/Bab-01/a.md");
        write_atomic(&scene, "protected").unwrap();
        let record = move_file_to_trash(tmp.path(), &scene, "a").unwrap();
        let trash = trash_dir(tmp.path());
        let mut manifest = load_manifest(&trash).unwrap();
        manifest.items[0].original_rel_path = "../../escape.md".into();
        save_manifest(&trash, &manifest).unwrap();
        assert!(restore_trashed_file(tmp.path(), &record.id).is_err());
        manifest.items[0].original_rel_path = "Manuscript/Bab-01/a.md".into();
        manifest.items[0].stored_file_name = "../../escape.md".into();
        save_manifest(&trash, &manifest).unwrap();
        assert!(restore_trashed_file(tmp.path(), &record.id).is_err());
        manifest.items[0].stored_file_name = record.stored_file_name.clone();
        save_manifest(&trash, &manifest).unwrap();
        let result = restore_with_manifest_saver(tmp.path(), &record.id, |dir, _| Err(LoomError::Io {
            path: dir.to_path_buf(), source: std::io::Error::other("injected failure")
        }));
        assert!(result.is_err());
        assert!(!scene.exists());
        assert!(trash.join(record.stored_file_name).exists());
        assert_eq!(load_manifest(&trash).unwrap().items.len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn restore_rejects_symlink_destination() {
        let tmp = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let scene = tmp.path().join("Manuscript/Bab/a.md");
        write_atomic(&scene, "data").unwrap();
        let record = move_file_to_trash(tmp.path(), &scene, "a").unwrap();
        fs::remove_dir(scene.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(outside.path(), scene.parent().unwrap()).unwrap();
        assert!(restore_trashed_file(tmp.path(), &record.id).is_err());
        assert!(!outside.path().join("a.md").exists());
    }

    #[test]
    fn soft_deletes_into_loom_trash_and_restores_cleanly() {
        let dir = tempfile::tempdir().expect("tempdir");
        let scene = dir.path().join("Manuscript/Bab-01/01-uji.md");
        write_atomic(&scene, "# Uji Adegan\n\nIsi naskah.\n").expect("write");

        let rec = move_file_to_trash(dir.path(), &scene, "Uji Adegan").expect("trash");
        assert!(!scene.exists());
        assert_eq!(list_trashed_files(dir.path()).unwrap().len(), 1);

        let restored_path = restore_trashed_file(dir.path(), &rec.id).expect("restore");
        assert_eq!(restored_path, scene);
        assert!(scene.exists());
        assert!(list_trashed_files(dir.path()).unwrap().is_empty());
    }
}
