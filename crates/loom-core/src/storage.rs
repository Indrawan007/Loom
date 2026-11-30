use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

use crate::error::{LoomError, Result};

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

#[cfg(test)]
mod tests {
    use super::*;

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
