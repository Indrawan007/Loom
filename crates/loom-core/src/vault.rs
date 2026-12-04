use std::fs;
use std::path::{Path, PathBuf};

use crate::error::{LoomError, Result};
use crate::frontmatter::{
    parse_document, render_document, update_frontmatter_in_raw, DocumentFrontmatter, SceneStatus,
};
use crate::goals::{DailyGoalSnapshot, DailyWritingTracker};
use crate::index::{BacklinkHit, HoverPreviewData, VaultIndex, WikiLinkCandidate};
use crate::project::{ProjectConfig, LOOM_DIR_NAME};
use crate::snapshot::{
    create_snapshot, list_snapshots, restore_snapshot, SnapshotRecord,
};
use crate::stats::TextStats;
use crate::storage::{read_text_file, write_atomic};
use crate::trash::{
    list_trashed_files, move_file_to_trash, permanently_delete_trashed_file,
    restore_trashed_file, TrashRecord,
};

/// Primary section inside The Binder (Left Sidebar).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum VaultSection {
    Manuscript,
    Worldbuilding,
}

impl VaultSection {
    pub fn title(&self) -> &'static str {
        match self {
            Self::Manuscript => "Manuscript (Naskah)",
            Self::Worldbuilding => "Worldbuilding (Lore)",
        }
    }
}

/// Metadata and cached statistics for a single `.md` file inside the Vault.
#[derive(Debug, Clone)]
pub struct VaultEntry {
    pub id: Option<String>,
    pub path: PathBuf,
    pub rel_path: PathBuf,
    pub section: VaultSection,
    /// Chapter folder or Worldbuilding category name (e.g. `"Bab-01"`, `"Characters"`).
    pub group: String,
    pub display_title: String,
    pub status: Option<SceneStatus>,
    pub pov: Option<String>,
    pub synopsis: Option<String>,
    pub notes: Option<String>,
    pub extra_properties: Vec<(String, String)>,
    pub stats: TextStats,
}

impl VaultEntry {
    /// Stable identifier for snapshots and ordering: prefers ULID `id`, falls back to relative path.
    pub fn stable_key(&self) -> String {
        if let Some(id) = self.id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            id.to_string()
        } else {
            self.rel_path.to_string_lossy().replace('\\', "/")
        }
    }
}

/// Represents an open local-first Loom Vault directory.
#[derive(Debug, Clone)]
pub struct Vault {
    pub root: PathBuf,
    pub config: ProjectConfig,
    pub entries: Vec<VaultEntry>,
    pub daily_tracker: DailyWritingTracker,
    pub index: VaultIndex,
}

impl Vault {
    /// Opens an existing local directory as a Loom Vault, scans `.md` files, and populates `.loom/index.db`.
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let root_ref = root.as_ref();
        if !root_ref.is_dir() {
            return Err(LoomError::InvalidVaultPath(root_ref.to_path_buf()));
        }

        let canonical_root = fs::canonicalize(root_ref).unwrap_or_else(|_| root_ref.to_path_buf());
        let fallback_title = canonical_root
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Proyek Novel")
            .to_string();

        let config = ProjectConfig::load(&canonical_root)?
            .unwrap_or_else(|| ProjectConfig::new(fallback_title));

        let mut entries = Vec::new();
        scan_markdown_dir(&canonical_root, &canonical_root, &mut entries)?;
        sort_entries(&mut entries, &config.binder.manuscript_order, &config.binder.chapter_order);

        let index = VaultIndex::open(&canonical_root)?;
        index.rebuild_all(&entries)?;

        let manuscript_words: usize = entries
            .iter()
            .filter(|e| e.section == VaultSection::Manuscript)
            .map(|e| e.stats.words)
            .sum();

        let daily_tracker = DailyWritingTracker::load_or_init(&canonical_root, manuscript_words)
            .unwrap_or_default();

        Ok(Self {
            root: canonical_root,
            config,
            entries,
            daily_tracker,
            index,
        })
    }

    /// Scaffolds a brand-new Loom Vault directory structure with starter files.
    pub fn init_new(root: impl AsRef<Path>, book_title: &str) -> Result<Self> {
        let root_path = root.as_ref();
        if root_path.join(LOOM_DIR_NAME).join("project.toml").exists() {
            return Err(LoomError::Io { path: root_path.to_path_buf(), source: std::io::Error::new(std::io::ErrorKind::AlreadyExists, "Vault already has a project configuration") });
        }
        fs::create_dir_all(root_path).map_err(|source| LoomError::Io {
            path: root_path.to_path_buf(),
            source,
        })?;

        for dir in [
            ".loom/snapshots",
            ".loom/trash",
            "Manuscript/Bab-01",
            "Worldbuilding/Characters",
            "Worldbuilding/Locations",
            "Worldbuilding/Lore",
        ] {
            let full = root_path.join(dir);
            fs::create_dir_all(&full).map_err(|source| LoomError::Io {
                path: full,
                source,
            })?;
        }

        let config = ProjectConfig::new(book_title);
        config.save(root_path)?;

        let first_scene = root_path.join("Manuscript/Bab-01/01-adegan-pembuka.md");
        if !first_scene.exists() {
            let mut fm = DocumentFrontmatter::new_scene("Adegan Pembuka");
            fm.synopsis = Some("Perkenalan tokoh utama dan suasana awal cerita.".to_string());
            let content = render_document(
                &fm,
                "# Adegan Pembuka\n\nMulai tulis kisahmu di sini...\n",
            )?;
            write_atomic(&first_scene, &content)?;
        }

        let first_char = root_path.join("Worldbuilding/Characters/tokoh-utama.md");
        if !first_char.exists() {
            let mut fm = DocumentFrontmatter::new_lore("Tokoh Utama", "Karakter");
            fm.synopsis = Some("Profil ringkas protagonis cerita.".to_string());
            fm.extra.insert(
                "peran".to_string(),
                serde_yml::Value::String("Protagonis".to_string()),
            );
            let content = render_document(
                &fm,
                "# Tokoh Utama\n\nCatat latar belakang, motivasi, dan ciri khas karakter di sini.\n",
            )?;
            write_atomic(&first_char, &content)?;
        }

        Self::open(root_path)
    }

    /// Rescans the directory tree from disk and refreshes the SQLite index.
    pub fn reload(&mut self) -> Result<()> {
        let mut entries = Vec::new();
        scan_markdown_dir(&self.root, &self.root, &mut entries)?;
        if let Some(cfg) = ProjectConfig::load(&self.root)? {
            self.config = cfg;
        }
        sort_entries(&mut entries, &self.config.binder.manuscript_order, &self.config.binder.chapter_order);
        self.index.rebuild_all(&entries)?;
        self.entries = entries;
        self.refresh_daily_progress();
        Ok(())
    }

    /// Persists a chapter's display title without changing its folder or scene paths.
    pub fn rename_chapter(&mut self, chapter: &str, title: &str) -> Result<()> {
        let title = title.trim();
        if title.is_empty() {
            return Err(LoomError::EmptyFileName);
        }
        if !self.manuscript_chapters().iter().any(|group| group == chapter) {
            return Err(LoomError::InvalidVaultPath(self.root.join("Manuscript").join(chapter)));
        }
        let mut config = self.config.clone();
        config.binder.chapter_titles.insert(chapter.to_string(), title.to_string());
        config.save(&self.root)?;
        self.config = config;
        Ok(())
    }

    /// Creates a chapter at the end of the manuscript, with an initial editable scene.
    pub fn create_chapter(&mut self, title: &str) -> Result<PathBuf> {
        let title = title.trim();
        if title.is_empty() {
            return Err(LoomError::EmptyFileName);
        }
        let visible_chapters = self.manuscript_chapters();
        let mut chapters = self.config.binder.chapter_order.clone();
        for chapter in &visible_chapters {
            if !chapters.contains(chapter) { chapters.push(chapter.clone()); }
        }
        let manuscript = self.root.join("Manuscript");
        let mut number = chapters.len() + 1;
        let folder = loop {
            let candidate = format!("Bab-{number:02}-{}", slugify(title));
            if !manuscript.join(&candidate).exists() {
                break candidate;
            }
            number += 1;
        };
        chapters.push(folder.clone());
        self.config.binder.chapter_order = chapters;
        self.config.save(&self.root)?;
        self.create_scene(Some(&folder), "Adegan Pembuka")
    }

    /// Creates a new Markdown scene inside `Manuscript/<chapter>/` and appends it to Binder order.
    pub fn create_scene(&mut self, chapter_folder: Option<&str>, title: &str) -> Result<PathBuf> {
        let clean_title = title.trim();
        if clean_title.is_empty() {
            return Err(LoomError::EmptyFileName);
        }

        let chapter = chapter_folder
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Bab-01");

        if std::path::Path::new(chapter).components().count() != 1
            || !matches!(std::path::Path::new(chapter).components().next(), Some(std::path::Component::Normal(_)))
        {
            return Err(LoomError::InvalidVaultPath(self.root.join("Manuscript").join(chapter)));
        }
        let folder = self.root.join("Manuscript").join(chapter);
        fs::create_dir_all(&folder).map_err(|source| LoomError::Io {
            path: folder.clone(),
            source,
        })?;

        let next_number = self.entries.iter()
            .filter(|e| e.section == VaultSection::Manuscript && e.group == chapter)
            .filter_map(|e| e.path.file_name()?.to_str()?.split('-').next()?.parse::<usize>().ok())
            .max().unwrap_or(0) + 1;

        let slug = slugify(clean_title);
        let target = unique_markdown_path(&folder, &format!("{:02}-{slug}", next_number));

        let fm = DocumentFrontmatter::new_scene(clean_title);
        let scene_ulid = fm.id.clone();
        let body = format!("# {clean_title}\n\n");
        let content = render_document(&fm, &body)?;
        write_atomic(&target, &content)?;

        // Snapshot the displayed order, including previously unlisted scenes, before appending.
        if let Some(id) = scene_ulid {
            let mut order = self.config.binder.manuscript_order.clone();
            for entry in self.entries.iter().filter(|e| e.section == VaultSection::Manuscript) {
                if order_index(&order, entry) == usize::MAX { order.push(entry.stable_key()); }
            }
            order.push(id);
            self.config.binder.manuscript_order = order;
            self.config.save(&self.root)?;
        }

        self.reload()?;
        Ok(target)
    }

    /// Creates a new Worldbuilding note inside `Worldbuilding/<category>/` and reloads the Vault.
    pub fn create_worldbuilding_note(&mut self, category: &str, title: &str) -> Result<PathBuf> {
        let clean_title = title.trim();
        if clean_title.is_empty() {
            return Err(LoomError::EmptyFileName);
        }

        let clean_cat = if category.trim().is_empty() {
            "Lore"
        } else {
            category.trim()
        };

        let category_path = Path::new(clean_cat);
        if category_path.components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
            return Err(LoomError::InvalidVaultPath(category_path.to_path_buf()));
        }
        let folder = self.root.join("Worldbuilding").join(category_path);
        // Reject symlinks which would redirect a new note outside the vault.
        let mut current = self.root.join("Worldbuilding");
        if current.is_symlink() { return Err(LoomError::InvalidVaultPath(current)); }
        for component in category_path.components() {
            current.push(component);
            if current.is_symlink() {
                return Err(LoomError::InvalidVaultPath(current));
            }
        }
        fs::create_dir_all(&folder).map_err(|source| LoomError::Io {
            path: folder.clone(),
            source,
        })?;

        let slug = slugify(clean_title);
        let target = unique_markdown_path(&folder, &slug);

        let fm = DocumentFrontmatter::new_lore(clean_title, clean_cat);
        let body = format!("# {clean_title}\n\n");
        let content = render_document(&fm, &body)?;
        write_atomic(&target, &content)?;

        self.reload()?;
        Ok(target)
    }

    /// Ensures a `.md` file has a persistent ULID `id` inside its YAML Frontmatter.
    pub fn ensure_entry_ulid(&mut self, path: &Path) -> Result<String> {
        if let Some(existing_id) = self
            .entry_by_path(path)
            .and_then(|e| e.id.clone())
            .filter(|s| !s.trim().is_empty())
        {
            return Ok(existing_id);
        }

        let raw = read_text_file(path)?;
        let mut assigned = String::new();
        let updated = update_frontmatter_in_raw(&raw, |fm| {
            assigned = fm.ensure_id();
        })?;
        write_atomic(path, &updated)?;
        self.update_entry_from_content(path, &updated);
        Ok(assigned)
    }

    /// Reorders `dragged_path` to the position of `target_path` inside `Manuscript` and persists `.loom/project.toml`.
    pub fn reorder_manuscript_entry(
        &mut self,
        dragged_path: &Path,
        target_path: &Path,
    ) -> Result<bool> {
        if dragged_path == target_path {
            return Ok(false);
        }

        let ms_paths: Vec<PathBuf> = self
            .entries
            .iter()
            .filter(|e| e.section == VaultSection::Manuscript)
            .map(|e| e.path.clone())
            .collect();

        let Some(from_idx) = ms_paths.iter().position(|p| p == dragged_path) else {
            return Ok(false);
        };
        let Some(to_idx) = ms_paths.iter().position(|p| p == target_path) else {
            return Ok(false);
        };

        // Do not rewrite open documents merely to reorder; existing IDs or paths are stable keys.
        let mut ordered_keys: Vec<String> = self
            .entries
            .iter()
            .filter(|e| e.section == VaultSection::Manuscript)
            .map(VaultEntry::stable_key)
            .collect();

        let item = ordered_keys.remove(from_idx);
        ordered_keys.insert(to_idx, item);

        // Keep missing (trashed) keys in their slots while reordering visible scenes.
        let visible: std::collections::HashSet<_> = ordered_keys.iter().cloned().collect();
        let mut reordered = ordered_keys.into_iter();
        let mut merged = Vec::new();
        for key in &self.config.binder.manuscript_order {
            if visible.contains(key) {
                if let Some(next) = reordered.next() { merged.push(next); }
            } else {
                merged.push(key.clone());
            }
        }
        merged.extend(reordered);
        self.config.binder.manuscript_order = merged;
        self.config.save(&self.root)?;
        sort_entries(&mut self.entries, &self.config.binder.manuscript_order, &self.config.binder.chapter_order);
        Ok(true)
    }

    /// Moves a Manuscript scene up (`-1`) or down (`+1`) within its Chapter group and saves `.loom/project.toml`.
    pub fn move_manuscript_entry_by_offset(&mut self, path: &Path, offset: isize) -> Result<bool> {
        let Some(group) = self
            .entry_by_path(path)
            .filter(|e| e.section == VaultSection::Manuscript)
            .map(|e| e.group.clone())
        else {
            return Ok(false);
        };

        let chapter_paths: Vec<PathBuf> = self
            .entries
            .iter()
            .filter(|e| e.section == VaultSection::Manuscript && e.group == group)
            .map(|e| e.path.clone())
            .collect();

        let Some(pos) = chapter_paths.iter().position(|p| p == path) else {
            return Ok(false);
        };
        let target_pos = pos as isize + offset;
        if target_pos < 0 || target_pos >= chapter_paths.len() as isize {
            return Ok(false);
        }

        let neighbor = &chapter_paths[target_pos as usize];
        self.reorder_manuscript_entry(path, neighbor)
    }

    /// Returns all scenes inside `chapter_group` in custom Binder order for Continuous Mode (*Scrivenings*).
    pub fn scenes_in_chapter(&self, chapter_group: &str) -> Vec<&VaultEntry> {
        self.entries
            .iter()
            .filter(|e| e.section == VaultSection::Manuscript && e.group == chapter_group)
            .collect()
    }

    /// Returns ordered unique chapter folder names inside `Manuscript/`.
    pub fn manuscript_chapters(&self) -> Vec<String> {
        let mut chapters: Vec<String> = Vec::new();
        for entry in self
            .entries
            .iter()
            .filter(|e| e.section == VaultSection::Manuscript)
        {
            if !chapters.iter().any(|g| g == &entry.group) {
                chapters.push(entry.group.clone());
            }
        }
        if let Ok(dirs) = fs::read_dir(self.root.join("Manuscript")) {
            for dir in dirs.flatten() {
                if dir.file_type().is_ok_and(|t| t.is_dir()) {
                    if let Some(name) = dir.file_name().to_str() {
                        if !name.starts_with('.') && !chapters.iter().any(|c| c == name) {
                            chapters.push(name.to_string());
                        }
                    }
                }
            }
        }
        chapters.sort_by(|a, b| {
            let position = |name: &String| self.config.binder.chapter_order.iter().position(|x| x == name).unwrap_or(usize::MAX);
            position(a).cmp(&position(b)).then_with(|| a.cmp(b))
        });
        chapters
    }

    /// Returns Manuscript scenes filtered optionally by chapter folder, preserving Binder order.
    pub fn manuscript_scenes(&self, chapter_filter: Option<&str>) -> Vec<&VaultEntry> {
        self.entries
            .iter()
            .filter(|e| {
                e.section == VaultSection::Manuscript
                    && chapter_filter.map_or(true, |ch| e.group == ch)
            })
            .collect()
    }

    fn preserve_binder_order(&mut self) -> Result<()> {
        let mut config = self.config.clone();
        for chapter in self.manuscript_chapters() {
            if !config.binder.chapter_order.contains(&chapter) {
                config.binder.chapter_order.push(chapter);
            }
        }
        for entry in self.entries.iter().filter(|e| e.section == VaultSection::Manuscript) {
            if order_index(&config.binder.manuscript_order, entry) == usize::MAX {
                config.binder.manuscript_order.push(entry.stable_key());
            }
        }
        config.save(&self.root)?;
        self.config = config;
        Ok(())
    }

    /// Soft-deletes `path` into `.loom/trash/` and reloads the Vault.
    pub fn move_entry_to_trash(&mut self, path: &Path) -> Result<TrashRecord> {
        let title = self
            .entry_by_path(path)
            .map(|e| e.display_title.clone())
            .unwrap_or_else(|| humanize_stem(path));

        self.preserve_binder_order()?;
        let record = move_file_to_trash(&self.root, path, &title)?;
        self.reload()?;
        let _ = self.daily_tracker.save(&self.root);
        Ok(record)
    }

    /// Moves a chapter's indexed scenes to Trash. Other files in the folder are untouched.
    /// Each scene can be restored separately; chapter ordering and title stay in the config.
    pub fn move_chapter_to_trash(&mut self, chapter: &str) -> Result<Vec<TrashRecord>> {
        let scenes: Vec<_> = self.scenes_in_chapter(chapter).iter()
            .map(|e| (e.path.clone(), e.display_title.clone())).collect();
        if !self.manuscript_chapters().iter().any(|c| c == chapter) {
            return Err(LoomError::InvalidVaultPath(self.root.join("Manuscript").join(chapter)));
        }
        self.preserve_binder_order()?;
        let mut records: Vec<TrashRecord> = Vec::new();
        for (path, title) in scenes {
            match move_file_to_trash(&self.root, &path, &title) {
                Ok(record) => records.push(record),
                Err(err) => {
                    for record in records.iter().rev() {
                        if let Err(restore_err) = restore_trashed_file(&self.root, &record.id) {
                            let _ = self.reload();
                            return Err(restore_err);
                        }
                    }
                    let _ = self.reload();
                    return Err(err);
                }
            }
        }
        // Remove the folder only if empty; never delete unrelated user files.
        let _ = fs::remove_dir(self.root.join("Manuscript").join(chapter));
        self.reload()?;
        let _ = self.daily_tracker.save(&self.root);
        Ok(records)
    }

    /// Lists soft-deleted entries inside `.loom/trash/`.
    pub fn list_trash(&self) -> Result<Vec<TrashRecord>> {
        list_trashed_files(&self.root)
    }

    /// Permanently deletes one item from the Trash.
    pub fn permanently_delete_from_trash(&self, trash_id: &str) -> Result<()> {
        permanently_delete_trashed_file(&self.root, trash_id)
    }

    /// Restores an entry from `.loom/trash/` and reloads the Vault.
    pub fn restore_from_trash(&mut self, trash_id: &str) -> Result<PathBuf> {
        let restored = restore_trashed_file(&self.root, trash_id)?;
        self.reload()?;
        let _ = self.daily_tracker.save(&self.root);
        Ok(restored)
    }

    /// Captures a local snapshot of `path`'s `content` inside `.loom/snapshots/`.
    pub fn take_snapshot(
        &mut self,
        path: &Path,
        content: &str,
        label: impl Into<String>,
    ) -> Result<SnapshotRecord> {
        let key = self
            .entry_by_path(path)
            .map(VaultEntry::stable_key)
            .unwrap_or_else(|| humanize_stem(path));
        create_snapshot(&self.root, &key, content, label)
    }

    /// Lists snapshots recorded for `path`.
    pub fn snapshots_for(&self, path: &Path) -> Result<Vec<SnapshotRecord>> {
        let Some(entry) = self.entry_by_path(path) else {
            return Ok(Vec::new());
        };
        list_snapshots(&self.root, &entry.stable_key())
    }

    /// Restores `snapshot_id` for `path` (automatically taking a safety backup snapshot first).
    pub fn restore_snapshot_for(
        &mut self,
        path: &Path,
        snapshot_id: &str,
        current_content: &str,
    ) -> Result<String> {
        let key = self
            .entry_by_path(path)
            .map(VaultEntry::stable_key)
            .unwrap_or_else(|| humanize_stem(path));
        let restored = restore_snapshot(&self.root, &key, snapshot_id, path, current_content)?;
        self.update_entry_from_content(path, &restored);
        Ok(restored)
    }

    /// Updates cached metadata, `TextStats`, and SQLite index for a single open document in memory,
    /// refreshing today's writing goal progress.
    pub fn update_entry_from_content(&mut self, path: &Path, raw_content: &str) {
        if let Some(entry) = self.entries.iter_mut().find(|e| e.path == path) {
            apply_parsed_metadata(entry, raw_content);
            let _ = self.index.reindex_document(entry, raw_content);
        }
        self.refresh_daily_progress();
    }

    pub fn backlinks_for_path(&self, path: &Path) -> Vec<BacklinkHit> {
        let Some(entry) = self.entry_by_path(path) else {
            return Vec::new();
        };
        self.index.backlinks_for(entry).unwrap_or_default()
    }

    pub fn tags_for_path(&self, path: &Path) -> Vec<String> {
        self.index.tags_for_document(path).unwrap_or_default()
    }

    pub fn autocomplete_wikilinks(&self, query: &str, limit: usize) -> Vec<WikiLinkCandidate> {
        self.index
            .autocomplete_candidates(query, limit)
            .unwrap_or_default()
    }

    pub fn resolve_hover_preview(&self, target: &str) -> Option<HoverPreviewData> {
        self.index.resolve_hover_preview(target).ok().flatten()
    }

    pub fn quick_search(&self, query: &str, limit: usize) -> Vec<WikiLinkCandidate> {
        self.index.quick_search(query, limit).unwrap_or_default()
    }

    /// Persists today's daily writing progress to `.loom/writing_stats.toml`.
    pub fn save_daily_progress(&self) {
        if self.root.join(LOOM_DIR_NAME).is_dir() {
            let _ = self.daily_tracker.save(&self.root);
        }
    }

    pub fn update_writing_targets(
        &mut self,
        daily_words: usize,
        manuscript_words: usize,
    ) -> Result<()> {
        self.config.targets.daily_words = daily_words.max(10);
        self.config.targets.manuscript_words = manuscript_words.max(100);
        self.config.save(&self.root)
    }

    pub fn daily_goal_progress(&self) -> DailyGoalSnapshot {
        self.daily_tracker
            .progress(self.config.targets.daily_words)
    }

    fn refresh_daily_progress(&mut self) {
        let total = self.manuscript_word_count();
        self.daily_tracker.record_manuscript_words(total);
    }

    /// Total words across all `Manuscript` scenes (excludes `Worldbuilding` notes per PRD 4.5).
    pub fn manuscript_word_count(&self) -> usize {
        self.entries
            .iter()
            .filter(|e| e.section == VaultSection::Manuscript)
            .map(|e| e.stats.words)
            .sum()
    }

    /// Total words across `Worldbuilding` notes.
    pub fn worldbuilding_word_count(&self) -> usize {
        self.entries
            .iter()
            .filter(|e| e.section == VaultSection::Worldbuilding)
            .map(|e| e.stats.words)
            .sum()
    }

    pub fn entry_by_path(&self, path: &Path) -> Option<&VaultEntry> {
        self.entries.iter().find(|e| e.path == path)
    }
}

fn sort_entries(entries: &mut [VaultEntry], custom_order: &[String], chapter_order: &[String]) {
    entries.sort_by(|a, b| {
        a.section
            .cmp(&b.section)
            .then_with(|| {
                if a.section == VaultSection::Manuscript {
                    // Keep scenes grouped cleanly by Chapter, then apply custom order inside/across chapters.
                    let chapter_position = |group: &str| chapter_order.iter().position(|item| item == group).unwrap_or(usize::MAX);
                    chapter_position(&a.group).cmp(&chapter_position(&b.group))
                        .then_with(|| a.group.cmp(&b.group)).then_with(|| {
                        if !custom_order.is_empty() {
                            let pos_a = order_index(custom_order, a);
                            let pos_b = order_index(custom_order, b);
                            pos_a.cmp(&pos_b)
                        } else {
                            std::cmp::Ordering::Equal
                        }
                    })
                } else {
                    a.group.cmp(&b.group)
                }
            })
            .then_with(|| a.rel_path.cmp(&b.rel_path))
    });
}

fn order_index(order: &[String], entry: &VaultEntry) -> usize {
    let normalized = entry.rel_path.to_string_lossy().replace('\\', "/");
    let stripped = normalized
        .strip_prefix("Manuscript/")
        .unwrap_or(&normalized);
    let entry_id = entry.id.as_deref();

    order
        .iter()
        .position(|item| {
            Some(item.as_str()) == entry_id || item == &normalized || item == stripped
        })
        .unwrap_or(usize::MAX)
}

fn scan_markdown_dir(root: &Path, current: &Path, out: &mut Vec<VaultEntry>) -> Result<()> {
    let read_dir = fs::read_dir(current).map_err(|source| LoomError::Io {
        path: current.to_path_buf(),
        source,
    })?;

    for item in read_dir {
        let item = item.map_err(|source| LoomError::Io {
            path: current.to_path_buf(),
            source,
        })?;
        let path = item.path();
        let file_name = match path.file_name().and_then(|n| n.to_str()) {
            Some(name) => name,
            None => continue,
        };

        if file_name.starts_with('.')
            || file_name == LOOM_DIR_NAME
            || file_name == "target"
            || file_name == "node_modules"
        {
            continue;
        }

        if path.is_dir() {
            scan_markdown_dir(root, &path, out)?;
        } else if path.is_file() && is_markdown_file(&path) {
            {
                let raw = read_text_file(&path)?;
                let rel_path = path.strip_prefix(root).unwrap_or(&path).to_path_buf();
                let (section, group) = classify_rel_path(&rel_path);
                let fallback_title = humanize_stem(&path);

                let mut entry = VaultEntry {
                    id: None,
                    path,
                    rel_path,
                    section,
                    group,
                    display_title: fallback_title,
                    status: None,
                    pov: None,
                    synopsis: None,
                    notes: None,
                    extra_properties: Vec::new(),
                    stats: TextStats::default(),
                };
                apply_parsed_metadata(&mut entry, &raw);
                out.push(entry);
            }
        }
    }

    Ok(())
}

fn apply_parsed_metadata(entry: &mut VaultEntry, raw_content: &str) {
    let fallback_title = humanize_stem(&entry.path);
    let parsed = parse_document(raw_content);
    let stats = TextStats::compute(raw_content);

    if let Some(fm) = parsed.frontmatter {
        let extra_properties = fm.extra_display_pairs();
        entry.id = fm.id.clone().filter(|s| !s.trim().is_empty());
        entry.display_title = fm
            .title
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or(fallback_title);
        entry.status = fm.status;
        entry.pov = fm.pov.filter(|s| !s.trim().is_empty());
        entry.synopsis = fm.synopsis.filter(|s| !s.trim().is_empty());
        entry.notes = fm.notes.filter(|s| !s.trim().is_empty());
        entry.extra_properties = extra_properties;
    } else {
        entry.id = None;
        entry.display_title = fallback_title;
        entry.status = None;
        entry.pov = None;
        entry.synopsis = None;
        entry.notes = None;
        entry.extra_properties.clear();
    }

    entry.stats = stats;
}

fn classify_rel_path(rel_path: &Path) -> (VaultSection, String) {
    let components: Vec<String> = rel_path
        .components()
        .filter_map(|c| c.as_os_str().to_str().map(ToOwned::to_owned))
        .collect();

    if components.is_empty() {
        return (VaultSection::Manuscript, "Umum".to_string());
    }

    let first_lower = components[0].to_ascii_lowercase();
    if matches!(
        first_lower.as_str(),
        "worldbuilding" | "lore" | "characters" | "karakter" | "locations" | "lokasi" | "notes"
    ) {
        let group = if components.len() >= 3 {
            components[1].clone()
        } else if first_lower == "worldbuilding" {
            "Umum".to_string()
        } else {
            components[0].clone()
        };
        return (VaultSection::Worldbuilding, group);
    }

    if matches!(first_lower.as_str(), "manuscript" | "naskah") {
        let group = if components.len() >= 3 {
            components[1].clone()
        } else {
            "Naskah Utama".to_string()
        };
        return (VaultSection::Manuscript, group);
    }

    let group = if components.len() >= 2 {
        components[0].clone()
    } else {
        "Dokumen".to_string()
    };
    (VaultSection::Manuscript, group)
}

fn is_markdown_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown"))
        .unwrap_or(false)
}

fn humanize_stem(path: &Path) -> String {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Tanpa Judul");

    let stripped = stem
        .trim_start_matches(|c: char| c.is_ascii_digit())
        .trim_start_matches(['-', '_', ' ']);
    let base = if stripped.is_empty() { stem } else { stripped };

    base.split(['-', '_'])
        .filter(|part| !part.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => {
                    let mut out = first.to_uppercase().to_string();
                    out.push_str(chars.as_str());
                    out
                }
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn slugify(title: &str) -> String {
    let slug: String = title
        .chars()
        .map(|c| {
            if c.is_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();

    let collapsed = slug
        .split('-')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-");

    if collapsed.is_empty() {
        "catatan".to_string()
    } else {
        collapsed
    }
}

fn unique_markdown_path(folder: &Path, stem: &str) -> PathBuf {
    let initial = folder.join(format!("{stem}.md"));
    if !initial.exists() {
        return initial;
    }
    for idx in 2..1000 {
        let candidate = folder.join(format!("{stem}-{idx}.md"));
        if !candidate.exists() {
            return candidate;
        }
    }
    folder.join(format!("{stem}-{}.md", ulid::Ulid::new()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_chapters_remain_visible_and_trashed_order_survives_reorder() {
        let dir = tempfile::tempdir().unwrap();
        let mut vault = Vault::init_new(dir.path(), "Order").unwrap();
        let a = vault.scenes_in_chapter("Bab-01")[0].path.clone();
        let b = vault.create_scene(Some("Bab-01"), "B").unwrap();
        let c = vault.create_scene(Some("Bab-01"), "C").unwrap();
        let trashed = vault.move_entry_to_trash(&b).unwrap();
        vault.reorder_manuscript_entry(&c, &a).unwrap();
        vault.restore_from_trash(&trashed.id).unwrap();
        let paths: Vec<_> = vault.scenes_in_chapter("Bab-01").iter().map(|e| e.path.clone()).collect();
        assert_eq!(paths, vec![c, b, a]);
        let empty = dir.path().join("Manuscript/Empty");
        fs::create_dir_all(&empty).unwrap();
        assert!(vault.manuscript_chapters().contains(&"Empty".to_string()));
        vault.move_chapter_to_trash("Empty").unwrap();
        assert!(!empty.exists());
    }

    #[test]
    fn restoring_after_new_content_keeps_original_order() {
        let dir = tempfile::tempdir().unwrap();
        let mut v = Vault::init_new(dir.path(), "Order").unwrap();
        let first = v.scenes_in_chapter("Bab-01")[0].path.clone();
        let second = v.create_scene(Some("Bab-01"), "Second").unwrap();
        let old = v.move_entry_to_trash(&first).unwrap();
        let third = v.create_scene(Some("Bab-01"), "Third").unwrap();
        v.restore_from_trash(&old.id).unwrap();
        let paths: Vec<_> = v.scenes_in_chapter("Bab-01").iter().map(|e| e.path.clone()).collect();
        assert_eq!(paths, vec![first, second, third]);
        let trashed = v.move_chapter_to_trash("Bab-01").unwrap();
        v.create_chapter("Later").unwrap();
        for item in trashed { v.restore_from_trash(&item.id).unwrap(); }
        assert_eq!(v.manuscript_chapters()[0], "Bab-01");
    }

    #[test]
    fn reject_worldbuilding_path_escape_and_existing_vault_init() {
        let dir = tempfile::tempdir().unwrap();
        let mut v = Vault::init_new(dir.path(), "Original").unwrap();
        assert!(v.create_worldbuilding_note("../outside", "X").is_err());
        assert!(v.create_worldbuilding_note("/tmp/outside", "X").is_err());
        assert!(Vault::init_new(dir.path(), "Overwrite").is_err());
        assert_eq!(Vault::open(dir.path()).unwrap().config.book.title, "Original");
    }

    #[test]
    fn trash_chapter_restores_scenes_and_preserves_title_and_order() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut vault = Vault::init_new(dir.path(), "Test").expect("init");
        let chapter = vault.manuscript_chapters()[0].clone();
        vault.rename_chapter(&chapter, "Judul baru").expect("rename");
        vault.create_scene(Some(&chapter), "Kedua").expect("second scene");
        let original: Vec<_> = vault.scenes_in_chapter(&chapter).iter().map(|e| e.path.clone()).collect();
        let other = vault.root.join("Manuscript").join(&chapter).join("notes.txt");
        fs::write(&other, "keep me").expect("other file");
        let records = vault.move_chapter_to_trash(&chapter).expect("trash chapter");
        assert_eq!(records.len(), 2);
        assert!(vault.scenes_in_chapter(&chapter).is_empty());
        assert!(other.exists());
        assert!(original.iter().all(|path| !path.exists()));
        let mut reopened = Vault::open(dir.path()).expect("reopen");
        for record in records.iter().rev() { reopened.restore_from_trash(&record.id).expect("restore"); }
        assert_eq!(reopened.scenes_in_chapter(&chapter).iter().map(|e| e.path.clone()).collect::<Vec<_>>(), original);
        assert_eq!(reopened.config.binder.chapter_titles.get(&chapter).map(String::as_str), Some("Judul baru"));
        assert!(reopened.list_trash().unwrap().is_empty());
    }

    #[test]
    fn renamed_chapter_persists_without_moving_scenes() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut vault = Vault::init_new(dir.path(), "Test").expect("init");
        let chapters = vault.manuscript_chapters();
        let chapter = &chapters[0];
        let paths: Vec<_> = vault.scenes_in_chapter(chapter).iter().map(|e| e.path.clone()).collect();
        assert!(vault.rename_chapter(chapter, "  ").is_err());
        assert!(vault.rename_chapter("missing", "Name").is_err());
        vault.rename_chapter(chapter, "  Ombak Pertama  ").expect("rename");
        let reopened = Vault::open(dir.path()).expect("reopen");
        assert_eq!(reopened.config.binder.chapter_titles.get(chapter).map(String::as_str), Some("Ombak Pertama"));
        assert_eq!(reopened.manuscript_chapters(), chapters);
        assert_eq!(reopened.scenes_in_chapter(chapter).iter().map(|e| e.path.clone()).collect::<Vec<_>>(), paths);
        let compiled = crate::compiler::compile_vault(&reopened, &crate::compiler::CompileOptions::from_vault(&reopened)).expect("compile");
        assert_eq!(compiled.chapters[0].title, "Ombak Pertama");
    }

    #[test]
    fn new_chapters_and_scenes_append_and_survive_reload() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut vault = Vault::init_new(dir.path(), "Test").expect("init");
        // External folders need not use numbered names or sort before newly created chapters.
        vault.create_scene(Some("Z-existing"), "Original").expect("external chapter");
        let previous = vault.manuscript_chapters();
        let first = vault.create_chapter("A new chapter").expect("chapter");
        let chapter = vault.manuscript_chapters().last().unwrap().clone();
        assert_eq!(&vault.manuscript_chapters()[..previous.len()], previous.as_slice());
        assert_eq!(vault.scenes_in_chapter(&chapter)[0].path, first);
        let second = vault.create_scene(Some(&chapter), "Second").expect("scene");
        let third = vault.create_scene(Some(&chapter), "Third").expect("scene");
        let reopened = Vault::open(dir.path()).expect("reopen");
        assert_eq!(reopened.manuscript_chapters().last(), Some(&chapter));
        let paths: Vec<_> = reopened.scenes_in_chapter(&chapter).iter().map(|e| e.path.clone()).collect();
        assert_eq!(paths, vec![first, second, third]);
        assert!(vault.create_scene(Some("../outside"), "Invalid").is_err());
    }

    #[test]
    fn reorders_scenes_via_ulid_and_supports_trash_and_scrivenings() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut vault = Vault::init_new(dir.path(), "Lautan Kabut").expect("init vault");

        let s2 = vault
            .create_scene(Some("Bab-01"), "Jejak di Dermaga")
            .expect("create scene 2");
        let scenes = vault.scenes_in_chapter("Bab-01");
        assert_eq!(scenes.len(), 2);
        let s1 = scenes[0].path.clone();

        // Reorder scene 2 before scene 1 and verify persistence across Vault::open!
        vault
            .reorder_manuscript_entry(&s2, &s1)
            .expect("reorder");
        assert_eq!(vault.scenes_in_chapter("Bab-01")[0].path, s2);

        let reopened = Vault::open(dir.path()).expect("reopen");
        assert_eq!(reopened.scenes_in_chapter("Bab-01")[0].path, s2);

        // Soft-delete scene 2 into `.loom/trash/` and restore it!
        let trashed = vault.move_entry_to_trash(&s2).expect("move to trash");
        assert_eq!(vault.scenes_in_chapter("Bab-01").len(), 1);
        let restored_path = vault.restore_from_trash(&trashed.id).expect("restore");
        assert_eq!(restored_path, s2);
        assert_eq!(vault.scenes_in_chapter("Bab-01").len(), 2);
    }
}
