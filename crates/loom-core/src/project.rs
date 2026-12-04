use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::storage::{read_text_file, write_atomic};

pub const LOOM_DIR_NAME: &str = ".loom";
pub const PROJECT_TOML_NAME: &str = "project.toml";

/// Font family category for prose and structural editing in the main editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum EditorFontFamily {
    #[default]
    Serif,
    Sans,
    Monospace,
}

impl EditorFontFamily {
    pub fn to_index(self) -> u32 {
        match self {
            Self::Serif => 0,
            Self::Sans => 1,
            Self::Monospace => 2,
        }
    }

    pub fn from_index(idx: u32) -> Self {
        match idx {
            1 => Self::Sans,
            2 => Self::Monospace,
            _ => Self::Serif,
        }
    }

    pub fn css_stack(self) -> &'static str {
        match self {
            Self::Serif => "\"Literata\", \"Merriweather\", \"Noto Serif\", \"DejaVu Serif\", serif",
            Self::Sans => "\"Inter\", \"Cantarell\", \"Noto Sans\", sans-serif",
            Self::Monospace => "\"JetBrains Mono\", \"Fira Code\", \"Source Code Pro\", monospace",
        }
    }
}

/// Persisted typography & localization preferences inside `.loom/project.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditorAppearance {
    #[serde(default)]
    pub font_family: EditorFontFamily,
    #[serde(default = "default_font_size_pt")]
    pub font_size_pt: u32,
    #[serde(default = "default_max_width_px")]
    pub max_line_width_px: u32,
    #[serde(default = "default_line_spacing_px")]
    pub line_spacing_px: u32,
    #[serde(default = "default_ui_locale")]
    pub ui_locale: String,
}

fn default_font_size_pt() -> u32 {
    15
}

fn default_max_width_px() -> u32 {
    760
}

fn default_line_spacing_px() -> u32 {
    6
}

fn default_ui_locale() -> String {
    "id".to_string()
}

impl Default for EditorAppearance {
    fn default() -> Self {
        Self {
            font_family: EditorFontFamily::Serif,
            font_size_pt: default_font_size_pt(),
            max_line_width_px: default_max_width_px(),
            line_spacing_px: default_line_spacing_px(),
            ui_locale: default_ui_locale(),
        }
    }
}

/// Project-level configuration stored in `.loom/project.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectConfig {
    pub book: BookMetadata,

    #[serde(default)]
    pub targets: WritingTargets,

    /// Custom binder order (ULIDs or relative paths inside `Manuscript/`).
    #[serde(default)]
    pub binder: BinderOrder,

    /// Optional persisted editor typography & language settings.
    #[serde(default)]
    pub appearance: EditorAppearance,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookMetadata {
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default)]
    pub author: String,
    #[serde(default = "default_language")]
    pub language: String,
}

fn default_language() -> String {
    "id".to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WritingTargets {
    #[serde(default = "default_daily_goal")]
    pub daily_words: usize,
    #[serde(default = "default_manuscript_goal")]
    pub manuscript_words: usize,
}

fn default_daily_goal() -> usize {
    1_000
}

fn default_manuscript_goal() -> usize {
    80_000
}

impl Default for WritingTargets {
    fn default() -> Self {
        Self {
            daily_words: default_daily_goal(),
            manuscript_words: default_manuscript_goal(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BinderOrder {
    /// Ordered ULIDs / relative paths of scenes when customized via Drag-and-Drop.
    #[serde(default)]
    pub manuscript_order: Vec<String>,
    /// Chapter folder names in Binder order.
    #[serde(default)]
    pub chapter_order: Vec<String>,
    /// Display names keyed by the original chapter folder, without moving scene files.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub chapter_titles: std::collections::BTreeMap<String, String>,
}

impl ProjectConfig {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            book: BookMetadata {
                title: title.into(),
                subtitle: String::new(),
                author: String::new(),
                language: default_language(),
            },
            targets: WritingTargets::default(),
            binder: BinderOrder::default(),
            appearance: EditorAppearance::default(),
        }
    }

    pub fn load(vault_root: &Path) -> Result<Option<Self>> {
        let config_path = vault_root.join(LOOM_DIR_NAME).join(PROJECT_TOML_NAME);
        if !config_path.is_file() {
            return Ok(None);
        }
        let raw = read_text_file(&config_path)?;
        let parsed: Self = toml::from_str(&raw)?;
        Ok(Some(parsed))
    }

    pub fn save(&self, vault_root: &Path) -> Result<()> {
        let config_path = vault_root.join(LOOM_DIR_NAME).join(PROJECT_TOML_NAME);
        let serialized = toml::to_string_pretty(self)?;
        write_atomic(&config_path, &serialized)
    }
}
