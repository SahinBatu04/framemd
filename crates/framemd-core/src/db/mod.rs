mod games;
mod reanalyze;
mod schema;
mod sessions;
#[cfg(test)]
mod tests;

use rusqlite::Connection;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum DbError {
    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

pub type DbResult<T> = Result<T, DbError>;

/// Resolves default `%LOCALAPPDATA%\FrameMD\framemd.db` (or `FRAMEMD_DB_PATH` override).
pub fn default_db_path() -> PathBuf {
    if let Ok(env_path) = std::env::var("FRAMEMD_DB_PATH") {
        if !env_path.trim().is_empty() {
            return PathBuf::from(env_path);
        }
    }
    if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(local_app).join("FrameMD").join("framemd.db");
    }
    PathBuf::from("framemd.db")
}

/// SQLite WAL repository storing telemetry sessions, spikes, findings, config snapshots, and tracked games.
pub struct FrameMdDb {
    conn: Connection,
    path: PathBuf,
}

impl FrameMdDb {
    /// Opens (or creates) a SQLite WAL database at `path` and ensures the schema exists.
    pub fn open<P: AsRef<Path>>(path: P) -> DbResult<Self> {
        let path_buf = path.as_ref().to_path_buf();
        if let Some(parent) = path_buf.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let conn = Connection::open(&path_buf)?;
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            PRAGMA foreign_keys = ON;
            ",
        )?;
        let db = Self {
            conn,
            path: path_buf,
        };
        db.init_schema()?;
        Ok(db)
    }

    /// Opens an in-memory SQLite database for deterministic unit tests.
    pub fn open_in_memory() -> DbResult<Self> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        let db = Self {
            conn,
            path: PathBuf::from(":memory:"),
        };
        db.init_schema()?;
        Ok(db)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn db_size_bytes(&self) -> u64 {
        std::fs::metadata(&self.path).map(|m| m.len()).unwrap_or(0)
    }
}
