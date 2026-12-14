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
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod desktop {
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
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub use desktop::OsSecrets;

// TODO(YUZ-22-android-keystore): replace process-only storage with Android Keystore JNI.
// Never write unencrypted credentials into the application directory.
#[cfg(any(test, not(any(target_os = "macos", target_os = "windows"))))]
#[derive(Default)]
pub struct MemorySecretStore(
    std::sync::Mutex<std::collections::HashMap<String, StoredCredentials>>,
);
#[cfg(any(test, not(any(target_os = "macos", target_os = "windows"))))]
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
