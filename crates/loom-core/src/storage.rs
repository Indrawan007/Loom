use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

use crate::error::{LoomError, Result};
use fs2::FileExt;

/// Reads UTF-8 text from disk with path-rich error reporting.
pub fn read_text_file(path: &Path) -> Result<String> {
    fs::read_to_string(path).map_err(|source| LoomError::Io {
        path: path.to_path_buf(),
        source,
    })
}

/// Atomically writes UTF-8 content to `target` by writing to a sibling temporary
/// file first, flushing & syncing to disk, and performing an atomic `fs::rename`.
pub fn write_atomic(target: &Path, content: &str) -> Result<()> {
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    if !parent.exists() {
        fs::create_dir_all(parent).map_err(|source| LoomError::Io {
            path: parent.to_path_buf(),
            source,
        })?;
    }

    let file_name = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("document.md");
    let unique_suffix = ulid::Ulid::new().to_string();
    let temp_path = parent.join(format!(".{file_name}.{unique_suffix}.loom-tmp"));

    let write_result = (|| -> std::io::Result<()> {
        let mut file = File::create(&temp_path)?;
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp_path, target)?;
        Ok(())
    })();

    if let Err(source) = write_result {
        let _ = fs::remove_file(&temp_path);
        return Err(LoomError::Io {
            path: target.to_path_buf(),
            source,
        });
    }

    Ok(())
}

/// Conditional atomic replacement. The persistent sibling lock coordinates cooperating
/// Loom instances. Other editors may ignore it; compare and rename are not atomic together.
/// Returns false if the destination differs from `expected` or disappeared.
pub fn write_if_unchanged(target: &Path, expected: &str, content: &str) -> Result<bool> {
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    let name = target.file_name().and_then(|n| n.to_str()).unwrap_or("document.md");
    let lock_path = parent.join(format!(".{name}.loom-lock"));
    let lock = fs::OpenOptions::new().write(true).create(true).truncate(false).open(&lock_path)
        .map_err(|source| LoomError::Io { path: lock_path, source })?;
    lock.try_lock_exclusive().map_err(|source| LoomError::Io { path: target.to_path_buf(), source })?;
    let temp_path = parent.join(format!(".{name}.{}.loom-tmp", ulid::Ulid::new()));
    let result = (|| -> Result<bool> {
        let mut temp = fs::OpenOptions::new().write(true).create_new(true).open(&temp_path)
            .map_err(|source| LoomError::Io { path: temp_path.clone(), source })?;
        temp.write_all(content.as_bytes()).and_then(|_| temp.sync_all())
            .map_err(|source| LoomError::Io { path: temp_path.clone(), source })?;
        drop(temp);
        match fs::read_to_string(target) {
            Ok(current) if current == expected => {},
            Ok(_) => return Ok(false),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(source) => return Err(LoomError::Io { path: target.to_path_buf(), source }),
        }
        fs::rename(&temp_path, target).map_err(|source| LoomError::Io { path: target.to_path_buf(), source })?;
        Ok(true)
    })();
    let _ = fs::remove_file(temp_path);
    result
}

/// Saves a recovery copy without replacing an existing file.
pub fn write_new_file(target: &Path, content: &str) -> Result<()> {
    let mut file = fs::OpenOptions::new().write(true).create_new(true).open(target)
        .map_err(|source| LoomError::Io { path: target.to_path_buf(), source })?;
    if let Err(source) = file.write_all(content.as_bytes()).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(target);
        return Err(LoomError::Io { path: target.to_path_buf(), source });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conditional_write_preserves_external_edits_and_recovery_copy() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("scene.md");
        write_atomic(&path, "original").unwrap();
        assert!(write_if_unchanged(&path, "original", "local").unwrap());
        write_atomic(&path, "external").unwrap();
        assert!(!write_if_unchanged(&path, "local", "mine").unwrap());
        assert_eq!(read_text_file(&path).unwrap(), "external");
        assert!(write_new_file(&path, "mine").is_err());
        let copy = dir.path().join("copy.md");
        write_new_file(&copy, "mine").unwrap();
        assert_eq!(read_text_file(&copy).unwrap(), "mine");
        fs::remove_file(&path).unwrap();
        assert!(!write_if_unchanged(&path, "external", "mine").unwrap());
    }

    #[test]
    fn conditional_write_respects_cooperative_lock() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("scene.md");
        write_atomic(&path, "original").unwrap();
        let lock_path = dir.path().join(".scene.md.loom-lock");
        let lock = fs::OpenOptions::new().write(true).create(true).truncate(false).open(lock_path).unwrap();
        FileExt::try_lock_exclusive(&lock).unwrap();
        assert!(write_if_unchanged(&path, "original", "local").is_err());
        assert_eq!(read_text_file(&path).unwrap(), "original");
        FileExt::unlock(&lock).unwrap();
        assert!(write_if_unchanged(&path, "original", "local").unwrap());
    }

    #[test]
    fn atomic_write_creates_and_overwrites_cleanly() {
        let dir = tempfile::tempdir().expect("tempdir");
        let scene_path = dir.path().join("Manuscript/Bab-01/adegan-01.md");

        write_atomic(&scene_path, "Paragraf pertama.\n").expect("first write");
        assert_eq!(
            read_text_file(&scene_path).expect("read first"),
            "Paragraf pertama.\n"
        );

        write_atomic(&scene_path, "Paragraf revisi kedua.\n").expect("second write");
        assert_eq!(
            read_text_file(&scene_path).expect("read second"),
            "Paragraf revisi kedua.\n"
        );

        // Verify no leftover temporary files remain in the folder.
        let entries: Vec<_> = fs::read_dir(scene_path.parent().unwrap())
            .unwrap()
            .filter_map(|e| e.ok())
            .collect();
        assert_eq!(entries.len(), 1);
    }
}
