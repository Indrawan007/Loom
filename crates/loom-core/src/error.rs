use std::path::PathBuf;
use thiserror::Error;

/// Unified error type for `loom-core` operations.
#[derive(Debug, Error)]
pub enum LoomError {
    #[error("Gagal mengakses berkas '{path}': {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("Direktori Vault tidak ditemukan atau bukan folder valid: '{0}'")]
    InvalidVaultPath(PathBuf),

    #[error("Gagal mengurai YAML Frontmatter: {0}")]
    FrontmatterParse(#[from] serde_yml::Error),

    #[error("Gagal membaca konfigurasi proyek (.loom/project.toml): {0}")]
    ProjectTomlDe(#[from] toml::de::Error),

    #[error("Gagal menyimpan konfigurasi proyek (.loom/project.toml): {0}")]
    ProjectTomlSer(#[from] toml::ser::Error),

    #[error("Kesalahan indeks SQLite (.loom/index.db): {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("Kesalahan pemantau berkas (notify): {0}")]
    Watcher(#[from] notify::Error),

    #[error("Gagal mengompilasi/mengekspor naskah: {0}")]
    Export(String),

    #[error("Nama berkas tidak boleh kosong")]
    EmptyFileName,
}

pub type Result<T> = std::result::Result<T, LoomError>;
