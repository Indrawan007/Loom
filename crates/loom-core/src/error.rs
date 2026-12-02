use std::path::PathBuf;
use thiserror::Error;

/// Unified error type for `loom-core` operations.
#[derive(Debug, Error)]
pub enum LoomError {
    #[error("Could not access file '{path}': {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("Vault directory not found or invalid: '{0}'")]
    InvalidVaultPath(PathBuf),

    #[error("Could not parse YAML frontmatter: {0}")]
    FrontmatterParse(#[from] serde_yml::Error),

    #[error("Could not read project configuration (.loom/project.toml): {0}")]
    ProjectTomlDe(#[from] toml::de::Error),

    #[error("Could not save project configuration (.loom/project.toml): {0}")]
    ProjectTomlSer(#[from] toml::ser::Error),

    #[error("SQLite index error (.loom/index.db): {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("File watcher error (notify): {0}")]
    Watcher(#[from] notify::Error),

    #[error("Could not compile/export manuscript: {0}")]
    Export(String),

    #[error("File name cannot be empty")]
    EmptyFileName,
}

pub type Result<T> = std::result::Result<T, LoomError>;
