use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use crate::error::Result;
use crate::project::LOOM_DIR_NAME;

/// Monitors a Loom Vault directory for external `.md` creations, edits, or deletions,
/// while suppressing self-triggered atomic save events and `.loom/` cache updates.
pub struct VaultWatcher {
    _watcher: RecommendedWatcher,
    suppress_until_ms: Arc<AtomicU64>,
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
        let suppress_until_ms = Arc::new(AtomicU64::new(0));
        let suppress_clone = suppress_until_ms.clone();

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

                if now_epoch_ms() < suppress_clone.load(Ordering::Relaxed) {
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
            suppress_until_ms,
        })
    }

    /// Suppresses self-originated filesystem events for `650ms` around an internal atomic write.
    pub fn mark_internal_write(&self) {
        let until = now_epoch_ms().saturating_add(
            Duration::from_millis(650).as_millis() as u64,
        );
        self.suppress_until_ms.store(until, Ordering::Relaxed);
    }
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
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
