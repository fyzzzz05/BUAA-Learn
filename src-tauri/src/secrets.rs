use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct StoredCredentials {
    pub token: String,
    pub refresh: String,
    pub role: String,
    pub recording: Option<String>,
}

#[derive(Debug)]
pub struct SecretError;

pub trait SecretStore: Send + Sync {
    fn load(&self, owner: &str) -> Result<Option<StoredCredentials>, SecretError>;
    fn save(&self, owner: &str, creds: &StoredCredentials) -> Result<(), SecretError>;
    fn clear(&self, owner: &str) -> Result<(), SecretError>;
}

/// Private per-user credential store inside the app data directory (separate from SQLite).
/// Avoids macOS Keychain password prompts on ad-hoc / unsigned open-source builds while
/// keeping credentials owner-scoped, 0700/0600 restricted, and out of database exports.
pub struct FileSecretStore {
    root: PathBuf,
}

impl FileSecretStore {
    pub fn new(app_data_dir: &Path) -> Self {
        Self {
            root: app_data_dir.join("sessions"),
        }
    }

    fn path_for(&self, owner: &str) -> Result<PathBuf, SecretError> {
        if owner.is_empty()
            || !owner
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            return Err(SecretError);
        }
        Ok(self.root.join(format!("{owner}.json")))
    }

    fn ensure_dir(&self) -> Result<(), SecretError> {
        if !self.root.exists() {
            let mut builder = fs::DirBuilder::new();
            builder.recursive(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            builder.create(&self.root).map_err(|_| SecretError)?;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&self.root, fs::Permissions::from_mode(0o700));
        }
        Ok(())
    }
}

impl SecretStore for FileSecretStore {
    fn load(&self, owner: &str) -> Result<Option<StoredCredentials>, SecretError> {
        let path = self.path_for(owner)?;
        match fs::read_to_string(&path) {
            Ok(raw) => serde_json::from_str(&raw)
                .map(Some)
                .map_err(|_| SecretError),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(SecretError),
        }
    }

    fn save(&self, owner: &str, creds: &StoredCredentials) -> Result<(), SecretError> {
        self.ensure_dir()?;
        let path = self.path_for(owner)?;
        let tmp = path.with_extension(format!("tmp-{}", crate::bridge::token()));
        let bytes = serde_json::to_vec(creds).map_err(|_| SecretError)?;
        #[cfg(unix)]
        {
            use std::io::Write;
            use std::os::unix::fs::OpenOptionsExt;
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&tmp)
                .map_err(|_| SecretError)?;
            file.write_all(&bytes).map_err(|_| {
                let _ = fs::remove_file(&tmp);
                SecretError
            })?;
            file.sync_all().map_err(|_| {
                let _ = fs::remove_file(&tmp);
                SecretError
            })?;
        }
        #[cfg(not(unix))]
        {
            fs::write(&tmp, &bytes).map_err(|_| SecretError)?;
        }
        fs::rename(&tmp, &path).map_err(|_| {
            let _ = fs::remove_file(&tmp);
            SecretError
        })
    }

    fn clear(&self, owner: &str) -> Result<(), SecretError> {
        let path = self.path_for(owner)?;
        match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(SecretError),
        }
    }
}

#[cfg(target_os = "windows")]
mod windows_dpapi {
    use super::*;
    pub struct OsSecrets;
    fn entry(owner: &str) -> Result<keyring::Entry, SecretError> {
        keyring::Entry::new(
            "io.github.fyzzzz05.buaa-learn",
            &format!("school-session:{owner}"),
        )
        .map_err(|_| SecretError)
    }
    impl SecretStore for OsSecrets {
        fn load(&self, o: &str) -> Result<Option<StoredCredentials>, SecretError> {
            match entry(o)?.get_password() {
                Ok(s) => serde_json::from_str(&s).map(Some).map_err(|_| SecretError),
                Err(keyring::Error::NoEntry) => Ok(None),
                Err(_) => Err(SecretError),
            }
        }
        fn save(&self, o: &str, c: &StoredCredentials) -> Result<(), SecretError> {
            entry(o)?
                .set_password(&serde_json::to_string(c).map_err(|_| SecretError)?)
                .map_err(|_| SecretError)
        }
        fn clear(&self, o: &str) -> Result<(), SecretError> {
            match entry(o)?.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(_) => Err(SecretError),
            }
        }
    }
}
#[cfg(target_os = "windows")]
pub use windows_dpapi::OsSecrets;

#[cfg(test)]
#[derive(Default)]
pub struct MemorySecretStore(
    std::sync::Mutex<std::collections::HashMap<String, StoredCredentials>>,
);
#[cfg(test)]
impl SecretStore for MemorySecretStore {
    fn load(&self, o: &str) -> Result<Option<StoredCredentials>, SecretError> {
        Ok(self.0.lock().unwrap().get(o).cloned())
    }
    fn save(&self, o: &str, c: &StoredCredentials) -> Result<(), SecretError> {
        self.0.lock().unwrap().insert(o.into(), c.clone());
        Ok(())
    }
    fn clear(&self, o: &str) -> Result<(), SecretError> {
        self.0.lock().unwrap().remove(o);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_secret_store_round_trips_isolates_and_clears() {
        let dir = tempfile::tempdir().unwrap();
        let store = FileSecretStore::new(dir.path());
        let creds = StoredCredentials {
            token: "t1".into(),
            refresh: "r1".into(),
            role: "01".into(),
            recording: Some("rec1".into()),
        };
        assert!(store.load("owner_a").unwrap().is_none());
        store.save("owner_a", &creds).unwrap();
        assert!(store.load("owner_a").unwrap() == Some(creds.clone()));
        assert!(store.load("owner_b").unwrap().is_none());
        assert!(store.save("../escape", &creds).is_err());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(dir.path().join("sessions/owner_a.json"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }
        store.clear("owner_a").unwrap();
        assert!(store.load("owner_a").unwrap().is_none());
    }
}
