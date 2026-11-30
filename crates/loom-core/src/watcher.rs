use std::path::{Path, PathBuf};

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use crate::error::Result;
use crate::project::LOOM_DIR_NAME;

/// Monitors a Loom Vault directory for external `.md` creations, edits, or deletions,
/// while filtering `.loom/` cache updates and temporary files.
pub struct VaultWatcher {
    _watcher: RecommendedWatcher,
}

impl std::fmt::Debug for VaultWatcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VaultWatcher").finish_non_exhaustive()
    }
}

impl VaultWatcher {
    pub fn start<F>(vault_root: &Path, on_external_change: F) -> Result<Self>
    where
        F: Fn(Vec<PathBuf>) + Send + 'static,
    {
        let mut watcher =
            notify::recommended_watcher(move |res: std::result::Result<Event, notify::Error>| {
                let Ok(event) = res else {
                    return;
                };

                if !matches!(
                    event.kind,
                    EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_)
                ) {
                    return;
                }

                let relevant: Vec<PathBuf> = event
                    .paths
                    .into_iter()
                    .filter(|p| is_relevant_markdown_path(p))
                    .collect();

                if !relevant.is_empty() {
                    on_external_change(relevant);
                }
            })?;

        watcher.watch(vault_root, RecursiveMode::Recursive)?;

        Ok(Self {
            _watcher: watcher,
        })
    }

    /// Retained for callers; events are reconciled against disk baselines by the app.
    pub fn mark_internal_write(&self) {}
}

fn is_relevant_markdown_path(path: &Path) -> bool {
    for comp in path.components() {
        if let Some(s) = comp.as_os_str().to_str() {
            if s.starts_with('.') || s == LOOM_DIR_NAME || s == "target" || s == "node_modules" {
                return false;
            }
            if s.ends_with(".loom-tmp") {
                return false;
            }
        }
    }

    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown"))
        .unwrap_or(false)
}
