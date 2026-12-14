//! The engine: the user's profile, the local store and the provider settings,
//! opened from one data directory. Every operation the adapters and the CLI
//! expose goes through here.

use std::path::{Path, PathBuf};

use eb_domain::{Profile, ProviderInfo, Timestamp};
use eb_providers::{CredentialSource, Provider, ProviderError, SystemCredentials};
use eb_storage::{StorageError, Store};

#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("storage: {0}")]
    Storage(#[from] StorageError),
    #[error("provider: {0}")]
    Provider(#[from] ProviderError),
    #[error("invalid input: {0}")]
    Invalid(String),
    #[error("not found: {0}")]
    NotFound(String),
}

pub type CoreResult<T> = Result<T, CoreError>;

pub struct Engine {
    dir: PathBuf,
    profile: Profile,
    /// False until the profile has been written once (`ebuddy init`, or any
    /// settings change). An unsaved starter profile still works.
    profile_saved: bool,
    store: Store,
    credentials: Box<dyn CredentialSource>,
}

impl Engine {
    /// Opens (creating if needed) the data directory, with private permissions.
    pub fn open(dir: &Path) -> CoreResult<Engine> {
        eb_storage::ensure_private_dir(dir)?;
        let loaded = eb_storage::load_profile(dir)?;
        let profile_saved = loaded.is_some();
        let profile = loaded.unwrap_or_else(Profile::starter);
        let store = Store::open(dir)?;
        Ok(Engine {
            dir: dir.to_path_buf(),
            profile,
            profile_saved,
            store,
            credentials: Box::new(SystemCredentials),
        })
    }

    /// Opens the default data directory (`EB_DATA_DIR`, XDG, platform default).
    pub fn open_default() -> CoreResult<Engine> {
        let dir = eb_storage::data_dir()?;
        Engine::open(&dir)
    }

    pub fn with_credentials(mut self, credentials: Box<dyn CredentialSource>) -> Self {
        self.credentials = credentials;
        self
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn profile(&self) -> &Profile {
        &self.profile
    }

    pub fn profile_saved(&self) -> bool {
        self.profile_saved
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    /// Validates and persists a new profile; nothing changes on failure.
    pub fn set_profile(&mut self, profile: Profile) -> CoreResult<()> {
        profile
            .validate()
            .map_err(|errors| CoreError::Invalid(errors.join("; ")))?;
        eb_storage::save_profile(&self.dir, &profile)?;
        self.profile = profile;
        self.profile_saved = true;
        Ok(())
    }

    pub fn provider_info(&self) -> ProviderInfo {
        eb_providers::info_for(&self.profile.provider)
    }

    /// A provider the core runs itself. `Err(HostDelegated)` for `host`.
    pub fn provider(&self) -> CoreResult<Box<dyn Provider>> {
        Ok(eb_providers::build(
            &self.profile.provider,
            self.credentials.as_ref(),
        )?)
    }

    pub fn is_host_delegated(&self) -> bool {
        self.profile.provider.kind == eb_domain::ProviderKind::Host
    }

    /// Deletes every file English Buddy keeps (AT-032). Afterwards the engine
    /// holds an in-memory store and the starter profile, and writes nothing
    /// to disk unless asked to.
    pub fn delete_all_data(&mut self) -> CoreResult<()> {
        // Exports written by `data.export { to_file }` are ours too.
        if let Ok(entries) = std::fs::read_dir(&self.dir) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                let ours = name
                    .strip_prefix("export-")
                    .and_then(|rest| rest.strip_suffix(".json"))
                    .is_some_and(|ts| !ts.is_empty() && ts.chars().all(|c| c.is_ascii_digit()));
                if ours {
                    std::fs::remove_file(entry.path())
                        .map_err(|e| CoreError::Invalid(format!("cannot delete {name}: {e}")))?;
                }
            }
        }
        let old = std::mem::replace(&mut self.store, Store::open_in_memory()?);
        old.delete_all(&self.dir)?;
        self.profile = Profile::starter();
        self.profile_saved = false;
        Ok(())
    }

    pub fn store_mut(&mut self) -> &mut Store {
        &mut self.store
    }

    pub fn purge_expired(&mut self, now: Timestamp) -> CoreResult<usize> {
        let days = i64::from(self.profile.privacy.retention_days);
        Ok(self.store.purge_older_than(now - days * 86_400)?)
    }
}

/// Current time in unix seconds.
pub fn now() -> Timestamp {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
