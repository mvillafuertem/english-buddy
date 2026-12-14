//! Storage errors. Messages describe what went wrong and what to do, and never
//! include stored or prompt text.

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    /// No data directory could be resolved (no `EB_DATA_DIR`, XDG or `HOME`).
    #[error("cannot find a data directory: set EB_DATA_DIR or HOME")]
    NoDataDir,
    #[error("file system error: {0}")]
    Io(#[from] std::io::Error),
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    /// A stored file or record cannot be read. Nothing is overwritten.
    #[error("{what} is corrupt: {detail}")]
    Corrupt { what: String, detail: String },
    /// The profile failed validation, so it was not saved.
    #[error("invalid profile: {}", .0.join("; "))]
    InvalidProfile(Vec<String>),
    /// The database was written by a newer version of English Buddy.
    #[error(
        "the database uses schema version {found}, newer than this version supports \
         ({supported}); update English Buddy"
    )]
    NewerSchema { found: u32, supported: u32 },
    #[error("could not encode {what}: {detail}")]
    Encode { what: String, detail: String },
}

impl StorageError {
    /// A JSON record that cannot be decoded. Only the position and error class
    /// are kept: serde messages can quote the offending value.
    pub(crate) fn corrupt_json(what: impl Into<String>, e: &serde_json::Error) -> Self {
        StorageError::Corrupt {
            what: what.into(),
            detail: format!(
                "invalid JSON ({:?} error at line {}, column {})",
                e.classify(),
                e.line(),
                e.column()
            ),
        }
    }

    pub(crate) fn encode(what: impl Into<String>, e: &serde_json::Error) -> Self {
        StorageError::Encode {
            what: what.into(),
            detail: format!("{:?} error", e.classify()),
        }
    }
}
