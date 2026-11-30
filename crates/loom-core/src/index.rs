use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use rusqlite::{params, Connection, OptionalExtension};

use crate::error::{LoomError, Result};
use crate::frontmatter::split_frontmatter;
use crate::project::LOOM_DIR_NAME;
use crate::stats::normalize_wikilinks;
use crate::storage::read_text_file;
use crate::vault::{VaultEntry, VaultSection};
use crate::wikilinks::{extract_links_and_tags, normalize_link_key};

pub const INDEX_DB_NAME: &str = "index.db";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WikiLinkCandidate {
    pub path: PathBuf,
    pub title: String,
    pub group: String,
    pub is_worldbuilding: bool,
    pub synopsis: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoverPreviewData {
    pub path: PathBuf,
    pub title: String,
    pub category_badge: String,
    pub synopsis: Option<String>,
    pub properties_line: String,
    pub excerpt: String,
    pub words: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BacklinkHit {
    pub source_path: PathBuf,
    pub source_title: String,
    pub source_group: String,
    pub line_number: usize,
    pub context_snippet: String,
}

/// Embedded SQLite (`rusqlite`) link, tag, and metadata cache stored in `.loom/index.db`.
#[derive(Clone)]
pub struct VaultIndex {
    db_path: PathBuf,
    conn: Arc<Mutex<Connection>>,
}

impl fmt::Debug for VaultIndex {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("VaultIndex")
            .field("db_path", &self.db_path)
            .finish()
    }
}

impl VaultIndex {
    /// Opens or creates `.loom/index.db` inside `vault_root` (falling back to in-memory SQLite if needed).
    pub fn open(vault_root: &Path) -> Result<Self> {
        let loom_dir = vault_root.join(LOOM_DIR_NAME);
        let db_path = loom_dir.join(INDEX_DB_NAME);

        let conn = if fs::create_dir_all(&loom_dir).is_ok() {
            Connection::open(&db_path).or_else(|_| Connection::open_in_memory())?
        } else {
            Connection::open_in_memory()?
        };

        init_schema(&conn)?;
        Ok(Self {
            db_path,
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    /// Rebuilds the entire SQLite cache cleanly from the scanned `VaultEntry` slice.
    pub fn rebuild_all(&self, entries: &[VaultEntry]) -> Result<()> {
        let mut guard = self
            .conn
            .lock()
            .map_err(|_| rusqlite::Error::InvalidQuery)?;
        let tx = guard.transaction()?;

        tx.execute("DELETE FROM wikilinks", [])?;
        tx.execute("DELETE FROM tags", [])?;
        tx.execute("DELETE FROM documents", [])?;

        for entry in entries {
            if let Ok(raw) = read_text_file(&entry.path) {
                upsert_entry_in_tx(&tx, entry, &raw)?;
            }
        }

        tx.commit()?;
        Ok(())
    }

    /// Incrementally re-indexes a single modified or newly created `.md` document.
    pub fn reindex_document(&self, entry: &VaultEntry, raw_content: &str) -> Result<()> {
        let mut guard = self
            .conn
            .lock()
            .map_err(|_| rusqlite::Error::InvalidQuery)?;
        let tx = guard.transaction()?;
        upsert_entry_in_tx(&tx, entry, raw_content)?;
        tx.commit()?;
        Ok(())
    }

    /// Removes a deleted/trashed document and its outgoing links/tags from `.loom/index.db`.
    pub fn remove_document(&self, path: &Path) -> Result<()> {
        let key = path.to_string_lossy();
        let guard = self
            .conn
            .lock()
            .map_err(|_| rusqlite::Error::InvalidQuery)?;
        guard.execute("DELETE FROM wikilinks WHERE source_path = ?1", params![key.as_ref()])?;
        guard.execute("DELETE FROM tags WHERE source_path = ?1", params![key.as_ref()])?;
        guard.execute("DELETE FROM documents WHERE path = ?1", params![key.as_ref()])?;
        Ok(())
    }

    /// Returns ranked `[[WikiLink]]` autocomplete suggestions (Worldbuilding entries prioritized first).
    pub fn autocomplete_candidates(
        &self,
        raw_query: &str,
        limit: usize,
    ) -> Result<Vec<WikiLinkCandidate>> {
        let q = raw_query.trim().to_lowercase();
        let like_pattern = format!("%{q}%");
        let prefix_pattern = format!("{q}%");

        let guard = self
            .conn
            .lock()
            .map_err(|_| rusqlite::Error::InvalidQuery)?;

        let mut stmt = guard.prepare(
            "SELECT path, title, group_name, is_worldbuilding, synopsis
             FROM documents
             WHERE (?1 = '' OR lower(title) LIKE ?2 OR stem_norm LIKE ?2 OR lower(group_name) LIKE ?2)
             ORDER BY
               is_worldbuilding DESC,
               CASE WHEN lower(title) LIKE ?3 THEN 0 ELSE 1 END ASC,
               title COLLATE NOCASE ASC
             LIMIT ?4",
        )?;

        let rows = stmt.query_map(
            params![q, like_pattern, prefix_pattern, limit as i64],
            |row| {
                let p_str: String = row.get(0)?;
                let title: String = row.get(1)?;
                let group: String = row.get(2)?;
                let is_wb: i64 = row.get(3)?;
                let synopsis: Option<String> = row.get(4)?;
                Ok(WikiLinkCandidate {
                    path: PathBuf::from(p_str),
                    title,
                    group,
                    is_worldbuilding: is_wb != 0,
                    synopsis,
                })
            },
        )?;

        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    /// Quick Switcher search (`Ctrl+K` / `Ctrl+P`): supports `#tag` queries or title/group/synopsis search.
    pub fn quick_search(&self, query: &str, limit: usize) -> Result<Vec<WikiLinkCandidate>> {
        let trimmed = query.trim();
        if let Some(tag_q) = trimmed.strip_prefix('#') {
            return self.documents_matching_tag(tag_q.trim(), limit);
        }
        self.autocomplete_candidates(trimmed, limit)
    }

    /// Resolves a `[[Target]]` name into rich Hover Preview metadata if a matching note exists in the Vault.
    pub fn resolve_hover_preview(&self, target: &str) -> Result<Option<HoverPreviewData>> {
        let norm = normalize_link_key(target);
        if norm.is_empty() {
            return Ok(None);
        }

        let guard = self
            .conn
            .lock()
            .map_err(|_| rusqlite::Error::InvalidQuery)?;

        let result = guard
            .query_row(
                "SELECT path, title, section_label, group_name, synopsis, properties_line, excerpt, words
                 FROM documents
                 WHERE title_norm = ?1 OR stem_norm = ?1
                 ORDER BY is_worldbuilding DESC
                 LIMIT 1",
                params![norm],
                |row| {
                    let p_str: String = row.get(0)?;
                    let title: String = row.get(1)?;
                    let sec_lbl: String = row.get(2)?;
                    let group: String = row.get(3)?;
                    let synopsis: Option<String> = row.get(4)?;
                    let properties_line: String = row.get(5)?;
                    let excerpt: String = row.get(6)?;
                    let words: i64 = row.get(7)?;
                    Ok(HoverPreviewData {
                        path: PathBuf::from(p_str),
                        title,
                        category_badge: format!("{sec_lbl} • {group}"),
                        synopsis,
                        properties_line,
                        excerpt,
                        words: words.max(0) as usize,
                    })
                },
            )
            .optional()?;

        Ok(result)
    }

    /// Finds all incoming Backlinks (`[[...]]`) across the Vault that reference `entry`.
    pub fn backlinks_for(&self, entry: &VaultEntry) -> Result<Vec<BacklinkHit>> {
        let title_norm = normalize_link_key(&entry.display_title);
        let stem_norm = entry
            .path
            .file_stem()
            .and_then(|s| s.to_str())
            .map(normalize_link_key)
            .unwrap_or_else(|| title_norm.clone());
        let self_path = entry.path.to_string_lossy();

        let guard = self
            .conn
            .lock()
            .map_err(|_| rusqlite::Error::InvalidQuery)?;

        let mut stmt = guard.prepare(
            "SELECT w.source_path, d.title, d.group_name, w.line_number, w.context_snippet
             FROM wikilinks w
             JOIN documents d ON d.path = w.source_path
             WHERE (w.target_norm = ?1 OR w.target_norm = ?2)
               AND w.source_path != ?3
             ORDER BY d.is_worldbuilding ASC, d.group_name ASC, w.line_number ASC",
        )?;

        let rows = stmt.query_map(
            params![title_norm, stem_norm, self_path.as_ref()],
            |row| {
                let src: String = row.get(0)?;
                let title: String = row.get(1)?;
                let group: String = row.get(2)?;
                let line: i64 = row.get(3)?;
                let snippet: String = row.get(4)?;
                Ok(BacklinkHit {
                    source_path: PathBuf::from(src),
                    source_title: title,
                    source_group: group,
                    line_number: line.max(1) as usize,
                    context_snippet: snippet,
                })
            },
        )?;

        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    /// Lists all inline `#tags` + YAML frontmatter tags recorded for `path`.
    pub fn tags_for_document(&self, path: &Path) -> Result<Vec<String>> {
        let key = path.to_string_lossy();
        let guard = self
            .conn
            .lock()
            .map_err(|_| rusqlite::Error::InvalidQuery)?;
        let mut stmt = guard.prepare(
            "SELECT DISTINCT tag_name FROM tags WHERE source_path = ?1 ORDER BY tag_name ASC",
        )?;
        let rows = stmt.query_map(params![key.as_ref()], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    /// Returns documents tagged with `#tag_prefix`.
    pub fn documents_matching_tag(
        &self,
        tag_query: &str,
        limit: usize,
    ) -> Result<Vec<WikiLinkCandidate>> {
        let clean = tag_query.trim_start_matches('#').to_lowercase();
        let pattern = format!("%{clean}%");
        let guard = self
            .conn
            .lock()
            .map_err(|_| rusqlite::Error::InvalidQuery)?;
        let mut stmt = guard.prepare(
            "SELECT DISTINCT d.path, d.title, d.group_name, d.is_worldbuilding, d.synopsis
             FROM tags t
             JOIN documents d ON d.path = t.source_path
             WHERE t.tag_name LIKE ?1
             ORDER BY d.is_worldbuilding DESC, d.title COLLATE NOCASE ASC
             LIMIT ?2",
        )?;

        let rows = stmt.query_map(params![pattern, limit as i64], |row| {
            let p_str: String = row.get(0)?;
            Ok(WikiLinkCandidate {
                path: PathBuf::from(p_str),
                title: row.get(1)?,
                group: row.get(2)?,
                is_worldbuilding: row.get::<_, i64>(3)? != 0,
                synopsis: row.get(4)?,
            })
        })?;

        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }
}

fn init_schema(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;

         CREATE TABLE IF NOT EXISTS documents (
             path             TEXT PRIMARY KEY,
             ulid             TEXT,
             title            TEXT NOT NULL,
             title_norm       TEXT NOT NULL,
             stem_norm        TEXT NOT NULL,
             section_label    TEXT NOT NULL,
             group_name       TEXT NOT NULL,
             is_worldbuilding INTEGER NOT NULL,
             synopsis         TEXT,
             properties_line  TEXT NOT NULL,
             excerpt          TEXT NOT NULL,
             words            INTEGER NOT NULL
         );

         CREATE INDEX IF NOT EXISTS idx_docs_title_norm ON documents(title_norm);
         CREATE INDEX IF NOT EXISTS idx_docs_stem_norm  ON documents(stem_norm);

         CREATE TABLE IF NOT EXISTS wikilinks (
             id              INTEGER PRIMARY KEY AUTOINCREMENT,
             source_path     TEXT NOT NULL,
             target_raw      TEXT NOT NULL,
             target_norm     TEXT NOT NULL,
             alias           TEXT,
             line_number     INTEGER NOT NULL,
             context_snippet TEXT NOT NULL
         );

         CREATE INDEX IF NOT EXISTS idx_wl_target_norm ON wikilinks(target_norm);
         CREATE INDEX IF NOT EXISTS idx_wl_source_path ON wikilinks(source_path);

         CREATE TABLE IF NOT EXISTS tags (
             id          INTEGER PRIMARY KEY AUTOINCREMENT,
             source_path TEXT NOT NULL,
             tag_name    TEXT NOT NULL,
             line_number INTEGER NOT NULL
         );

         CREATE INDEX IF NOT EXISTS idx_tags_name   ON tags(tag_name);
         CREATE INDEX IF NOT EXISTS idx_tags_source ON tags(source_path);",
    )?;
    Ok(())
}

fn upsert_entry_in_tx(
    tx: &rusqlite::Transaction<'_>,
    entry: &VaultEntry,
    raw_content: &str,
) -> Result<()> {
    let path_str = entry.path.to_string_lossy();
    let title_norm = normalize_link_key(&entry.display_title);
    let stem_norm = entry
        .path
        .file_stem()
        .and_then(|s| s.to_str())
        .map(normalize_link_key)
        .unwrap_or_else(|| title_norm.clone());

    let (section_label, is_wb) = match entry.section {
        VaultSection::Manuscript => ("Manuscript", 0i64),
        VaultSection::Worldbuilding => ("Worldbuilding", 1i64),
    };

    let props_line = entry
        .extra_properties
        .iter()
        .take(4)
        .map(|(k, v)| format!("{k}: {v}"))
        .collect::<Vec<_>>()
        .join("  •  ");

    let excerpt = extract_clean_excerpt(raw_content);

    tx.execute(
        "INSERT INTO documents (
             path, ulid, title, title_norm, stem_norm, section_label, group_name,
             is_worldbuilding, synopsis, properties_line, excerpt, words
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
         ON CONFLICT(path) DO UPDATE SET
             ulid = excluded.ulid,
             title = excluded.title,
             title_norm = excluded.title_norm,
             stem_norm = excluded.stem_norm,
             section_label = excluded.section_label,
             group_name = excluded.group_name,
             is_worldbuilding = excluded.is_worldbuilding,
             synopsis = excluded.synopsis,
             properties_line = excluded.properties_line,
             excerpt = excluded.excerpt,
             words = excluded.words",
        params![
            path_str.as_ref(),
            entry.id.as_deref(),
            &entry.display_title,
            title_norm,
            stem_norm,
            section_label,
            &entry.group,
            is_wb,
            entry.synopsis.as_deref(),
            props_line,
            excerpt,
            entry.stats.words as i64,
        ],
    )?;

    tx.execute(
        "DELETE FROM wikilinks WHERE source_path = ?1",
        params![path_str.as_ref()],
    )?;
    tx.execute(
        "DELETE FROM tags WHERE source_path = ?1",
        params![path_str.as_ref()],
    )?;

    let extracted = extract_links_and_tags(raw_content);

    for wl in extracted.wikilinks {
        tx.execute(
            "INSERT INTO wikilinks (source_path, target_raw, target_norm, alias, line_number, context_snippet)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                path_str.as_ref(),
                wl.target,
                wl.target_norm,
                wl.alias,
                wl.line_number as i64,
                wl.context_snippet,
            ],
        )?;
    }

    for tag in extracted.tags {
        tx.execute(
            "INSERT INTO tags (source_path, tag_name, line_number) VALUES (?1, ?2, ?3)",
            params![path_str.as_ref(), tag.tag, tag.line_number as i64],
        )?;
    }

    // Also index YAML frontmatter `tags: [...]` if present!
    let (raw_fm, _) = split_frontmatter(raw_content);
    if raw_fm.is_some() {
        let parsed = crate::frontmatter::parse_document(raw_content);
        if let Some(fm) = parsed.frontmatter {
            for fm_tag in fm.tags {
                let clean = fm_tag.trim().trim_start_matches('#').to_lowercase();
                if !clean.is_empty() {
                    tx.execute(
                        "INSERT INTO tags (source_path, tag_name, line_number) VALUES (?1, ?2, 1)",
                        params![path_str.as_ref(), clean],
                    )?;
                }
            }
        }
    }

    let _ = LoomError::EmptyFileName; // keep error import referenced cleanly
    Ok(())
}

fn extract_clean_excerpt(raw_markdown: &str) -> String {
    let (_fm, body) = split_frontmatter(raw_markdown);
    let mut collected = String::new();
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed == "***" || trimmed == "---" {
            continue;
        }
        if !collected.is_empty() {
            collected.push(' ');
        }
        collected.push_str(&normalize_wikilinks(trimmed));
        if collected.chars().count() >= 180 {
            break;
        }
    }
    if collected.chars().count() <= 180 {
        collected
    } else {
        let short: String = collected.chars().take(180).collect();
        format!("{short}…")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::write_atomic;
    use crate::vault::Vault;

    #[test]
    fn indexes_wikilinks_backlinks_hover_cards_and_tags_in_sqlite() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut vault = Vault::init_new(dir.path(), "Uji Indeks").expect("init");

        let char_path = vault
            .create_worldbuilding_note("Characters", "Arya Wijaya")
            .expect("create char");
        write_atomic(
            &char_path,
            "---\ntitle: Arya Wijaya\nsynopsis: Kartografer muda\nperan: Protagonis\n---\n\n# Arya Wijaya\n\nPenjelajah laut utara.\n",
        )
        .expect("write char");

        let scene_path = vault
            .create_scene(Some("Bab-01"), "Pelayaran Malam")
            .expect("create scene");
        write_atomic(
            &scene_path,
            "---\ntitle: Pelayaran Malam\n---\n\n# Pelayaran Malam\n\n[[Arya Wijaya|Arya]] menatap kabut #awal-cerita.\n",
        )
        .expect("write scene");

        vault.reload().expect("reload");

        // 1. Autocomplete should prioritize Arya Wijaya
        let cands = vault
            .index
            .autocomplete_candidates("Arya", 10)
            .expect("autocomplete");
        assert!(!cands.is_empty());
        assert_eq!(cands[0].title, "Arya Wijaya");
        assert!(cands[0].is_worldbuilding);

        // 2. Hover Preview resolves `[[Arya Wijaya]]`
        let preview = vault
            .index
            .resolve_hover_preview("Arya Wijaya")
            .expect("resolve")
            .expect("found");
        assert_eq!(preview.synopsis.as_deref(), Some("Kartografer muda"));
        assert!(preview.properties_line.contains("peran: Protagonis"));

        // 3. Backlinks on Arya Wijaya finds `Pelayaran Malam` with context snippet!
        let arya_entry = vault.entry_by_path(&char_path).expect("arya entry");
        let backlinks = vault.index.backlinks_for(arya_entry).expect("backlinks");
        assert_eq!(backlinks.len(), 1);
        assert_eq!(backlinks[0].source_title, "Pelayaran Malam");
        assert!(backlinks[0].context_snippet.contains("Arya menatap kabut"));

        // 4. Tag query `#awal-cerita` finds `Pelayaran Malam`
        let tagged = vault
            .index
            .quick_search("#awal-cerita", 10)
            .expect("tag search");
        assert_eq!(tagged.len(), 1);
        assert_eq!(tagged[0].title, "Pelayaran Malam");
    }
}
