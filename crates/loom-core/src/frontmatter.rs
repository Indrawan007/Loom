use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::Result;

/// Editorial draft status of a scene or note.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SceneStatus {
    #[default]
    #[serde(rename = "todo", alias = "To Do", alias = "to_do", alias = "belum")]
    ToDo,
    #[serde(
        rename = "first_draft",
        alias = "First Draft",
        alias = "draft",
        alias = "draf_awal"
    )]
    FirstDraft,
    #[serde(rename = "revised", alias = "Revised", alias = "revisi")]
    Revised,
    #[serde(rename = "final", alias = "Final", alias = "selesai")]
    Final,
}

impl SceneStatus {
    pub const ALL: [SceneStatus; 4] = [
        SceneStatus::ToDo,
        SceneStatus::FirstDraft,
        SceneStatus::Revised,
        SceneStatus::Final,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            Self::ToDo => "To Do",
            Self::FirstDraft => "First Draft",
            Self::Revised => "Revised",
            Self::Final => "Final",
        }
    }

    pub fn css_class(&self) -> &'static str {
        match self {
            Self::ToDo => "status-todo",
            Self::FirstDraft => "status-draft",
            Self::Revised => "status-revised",
            Self::Final => "status-final",
        }
    }

    pub fn to_dropdown_index(status: Option<Self>) -> u32 {
        match status {
            None => 0,
            Some(Self::ToDo) => 1,
            Some(Self::FirstDraft) => 2,
            Some(Self::Revised) => 3,
            Some(Self::Final) => 4,
        }
    }

    pub fn from_dropdown_index(idx: u32) -> Option<Self> {
        match idx {
            1 => Some(Self::ToDo),
            2 => Some(Self::FirstDraft),
            3 => Some(Self::Revised),
            4 => Some(Self::Final),
            _ => None,
        }
    }
}

/// Structured YAML Frontmatter located at the top of a Markdown file.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DocumentFrontmatter {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub synopsis: Option<String>,

    /// Private author revision notes (displayed in Right Inspector, excluded from export).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<SceneStatus>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pov: Option<String>,

    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,

    /// Preserves custom worldbuilding metadata (e.g. `peran`, `usia`, `lokasi`).
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_yml::Value>,
}

impl DocumentFrontmatter {
    pub fn new_scene(title: impl Into<String>) -> Self {
        Self {
            id: Some(ulid::Ulid::new().to_string()),
            title: Some(title.into()),
            synopsis: Some(String::new()),
            notes: None,
            status: Some(SceneStatus::FirstDraft),
            pov: None,
            tags: Vec::new(),
            extra: BTreeMap::new(),
        }
    }

    pub fn new_lore(title: impl Into<String>, category: &str) -> Self {
        let mut extra = BTreeMap::new();
        extra.insert(
            "kategori".to_string(),
            serde_yml::Value::String(category.to_string()),
        );
        Self {
            id: Some(ulid::Ulid::new().to_string()),
            title: Some(title.into()),
            synopsis: Some(String::new()),
            notes: None,
            status: None,
            pov: None,
            tags: Vec::new(),
            extra,
        }
    }

    /// Ensures the document has a stable ULID `id` for rename-resilient tracking.
    pub fn ensure_id(&mut self) -> String {
        if let Some(existing) = self.id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            return existing.to_string();
        }
        let generated = ulid::Ulid::new().to_string();
        self.id = Some(generated.clone());
        generated
    }

    /// Converts custom YAML values into clean human-readable strings for the Inspector UI.
    pub fn extra_display_pairs(&self) -> Vec<(String, String)> {
        self.extra
            .iter()
            .map(|(k, v)| (k.clone(), format_yaml_value(v)))
            .collect()
    }

    /// Inserts or updates a custom worldbuilding YAML property (e.g. `peran`, `usia`, `asal`).
    pub fn upsert_extra_property(&mut self, key: impl Into<String>, value: impl Into<String>) {
        let k = key.into();
        if !k.trim().is_empty() {
            self.extra
                .insert(k.trim().to_string(), serde_yml::Value::String(value.into()));
        }
    }

    /// Removes a custom worldbuilding YAML property by key.
    pub fn remove_extra_property(&mut self, key: &str) {
        self.extra.remove(key);
    }
}

fn format_yaml_value(val: &serde_yml::Value) -> String {
    match val {
        serde_yml::Value::Null => "-".to_string(),
        serde_yml::Value::Bool(b) => b.to_string(),
        serde_yml::Value::Number(n) => n.to_string(),
        serde_yml::Value::String(s) => s.clone(),
        serde_yml::Value::Sequence(seq) => seq
            .iter()
            .map(format_yaml_value)
            .collect::<Vec<_>>()
            .join(", "),
        serde_yml::Value::Mapping(map) => map
            .iter()
            .map(|(k, v)| format!("{}: {}", format_yaml_value(k), format_yaml_value(v)))
            .collect::<Vec<_>>()
            .join(", "),
        serde_yml::Value::Tagged(tagged) => format_yaml_value(&tagged.value),
    }
}

/// Result of splitting a Markdown document into optional YAML Frontmatter and prose body.
#[derive(Debug, Clone)]
pub struct ParsedDocument<'a> {
    pub frontmatter: Option<DocumentFrontmatter>,
    pub raw_frontmatter: Option<&'a str>,
    pub body: &'a str,
    pub frontmatter_error: Option<String>,
}

/// Splits raw Markdown into `(raw_yaml_frontmatter, markdown_body)`.
pub fn split_frontmatter(raw: &str) -> (Option<&str>, &str) {
    let rest = if let Some(stripped) = raw.strip_prefix("---\n") {
        stripped
    } else if let Some(stripped) = raw.strip_prefix("---\r\n") {
        stripped
    } else {
        return (None, raw);
    };

    let mut offset = 0usize;
    for line in rest.split_inclusive('\n') {
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed == "---" || trimmed == "..." {
            let yaml_slice = &rest[..offset];
            let body_slice = &rest[offset + line.len()..];
            return (Some(yaml_slice), body_slice);
        }
        offset += line.len();
    }

    (None, raw)
}

/// Parses frontmatter leniently so live-typing incomplete YAML never crashes the editor.
pub fn parse_document(raw: &str) -> ParsedDocument<'_> {
    let (raw_fm, body) = split_frontmatter(raw);
    match raw_fm {
        Some(yaml) if !yaml.trim().is_empty() => {
            match serde_yml::from_str::<DocumentFrontmatter>(yaml) {
                Ok(fm) => ParsedDocument {
                    frontmatter: Some(fm),
                    raw_frontmatter: Some(yaml),
                    body,
                    frontmatter_error: None,
                },
                Err(err) => ParsedDocument {
                    frontmatter: None,
                    raw_frontmatter: Some(yaml),
                    body,
                    frontmatter_error: Some(err.to_string()),
                },
            }
        }
        Some(yaml) => ParsedDocument {
            frontmatter: Some(DocumentFrontmatter::default()),
            raw_frontmatter: Some(yaml),
            body,
            frontmatter_error: None,
        },
        None => ParsedDocument {
            frontmatter: None,
            raw_frontmatter: None,
            body: raw,
            frontmatter_error: None,
        },
    }
}

/// Serializes `DocumentFrontmatter` + Markdown prose body into a valid `.md` document.
pub fn render_document(frontmatter: &DocumentFrontmatter, body: &str) -> Result<String> {
    let yaml = serde_yml::to_string(frontmatter)?;
    let yaml_clean = yaml.trim_start_matches("---\n").trim_end();
    let body_clean = body.trim_start_matches(['\r', '\n']);
    if yaml_clean.is_empty() || yaml_clean == "{}" {
        Ok(body_clean.to_string())
    } else {
        Ok(format!("---\n{yaml_clean}\n---\n\n{body_clean}"))
    }
}

/// Mutates structured YAML Frontmatter inside `raw_markdown` while preserving the prose body
/// and custom `extra` properties, ensuring a stable `ULID` `id` is assigned.
pub fn update_frontmatter_in_raw(
    raw_markdown: &str,
    mutate: impl FnOnce(&mut DocumentFrontmatter),
) -> Result<String> {
    let parsed = parse_document(raw_markdown);
    // If existing YAML had a syntax error, return it as a parse error rather than clobbering raw YAML.
    if let Some(raw_yaml) = parsed.raw_frontmatter {
        if parsed.frontmatter.is_none() && !raw_yaml.trim().is_empty() {
            let _: DocumentFrontmatter = serde_yml::from_str(raw_yaml)?;
        }
    }

    let mut fm = parsed.frontmatter.unwrap_or_default();
    fm.ensure_id();
    mutate(&mut fm);
    render_document(&fm, parsed.body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_and_parses_yaml_frontmatter() {
        let doc = "---\ntitle: Kapal Terakhir\nstatus: first_draft\npov: Arya\nnotes: Perjelas cuaca dingin\nperan: Protagonis\n---\n\nKabut turun perlahan di dermaga.\n";
        let parsed = parse_document(doc);

        assert!(parsed.frontmatter_error.is_none());
        let fm = parsed.frontmatter.expect("frontmatter");
        assert_eq!(fm.title.as_deref(), Some("Kapal Terakhir"));
        assert_eq!(fm.status, Some(SceneStatus::FirstDraft));
        assert_eq!(fm.pov.as_deref(), Some("Arya"));
        assert_eq!(fm.notes.as_deref(), Some("Perjelas cuaca dingin"));
        assert_eq!(
            fm.extra_display_pairs(),
            vec![("peran".to_string(), "Protagonis".to_string())]
        );
        assert_eq!(parsed.body.trim(), "Kabut turun perlahan di dermaga.");
    }

    #[test]
    fn updates_frontmatter_without_losing_body_or_extra_fields() {
        let doc = "---\ntitle: Adegan Satu\nperan: Antagonis\n---\n\nIsi paragraf tetap utuh.\n";
        let updated = update_frontmatter_in_raw(doc, |fm| {
            fm.status = Some(SceneStatus::Revised);
            fm.synopsis = Some("Ringkasan baru.".to_string());
            fm.notes = Some("Cek dialog.".to_string());
        })
        .expect("update frontmatter");

        let reparsed = parse_document(&updated);
        let fm = reparsed.frontmatter.expect("fm");
        assert!(fm.id.is_some());
        assert_eq!(fm.status, Some(SceneStatus::Revised));
        assert_eq!(fm.synopsis.as_deref(), Some("Ringkasan baru."));
        assert_eq!(fm.notes.as_deref(), Some("Cek dialog."));
        assert_eq!(fm.extra.get("peran").and_then(|v| v.as_str()), Some("Antagonis"));
        assert_eq!(reparsed.body.trim(), "Isi paragraf tetap utuh.");
    }
}
