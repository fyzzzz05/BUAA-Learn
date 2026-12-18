// Only the native login client can read a saved password. Each install gets
// a random slot, so debug builds and separate profiles cannot share entries.
#[derive(Default)]
pub(crate) struct Vault {
    #[cfg(test)]
    entries: std::sync::Mutex<std::collections::HashMap<String, String>>,
    #[cfg(test)]
    calls: std::sync::atomic::AtomicUsize,
    #[cfg(test)]
    pub enabled: std::sync::atomic::AtomicBool,
    #[cfg(test)]
    pub deny_writes: std::sync::atomic::AtomicBool,
}

impl Vault {
    pub fn supported(&self) -> bool {
        #[cfg(test)]
        {
            self.enabled.load(std::sync::atomic::Ordering::SeqCst)
        }
        #[cfg(not(test))]
        {
            cfg!(any(target_os = "windows", target_os = "android"))
        }
    }
}

#[cfg(all(not(test), any(target_os = "windows", target_os = "android")))]
impl Vault {
    fn entry(slot: &str) -> Result<keyring::Entry, ()> {
        #[cfg(target_os = "android")]
        {
            static READY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
            if !*READY
                .get_or_init(|| android_keyring::set_android_keyring_credential_builder().is_ok())
            {
                return Err(());
            }
        }
        keyring::Entry::new("io.github.fyzzzz05.buaa-learn.cas", slot).map_err(|_| ())
    }

    pub fn read(&self, slot: &str) -> Result<String, ()> {
        Self::entry(slot)?.get_password().map_err(|_| ())
    }

    pub fn write(&self, slot: &str, password: Option<&str>) -> Result<(), ()> {
        let entry = Self::entry(slot)?;
        match password {
            Some(p) => entry.set_password(p).map_err(|_| ()),
            None => match entry.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                _ => Err(()),
            },
        }
    }
}

#[cfg(all(not(test), not(any(target_os = "windows", target_os = "android"))))]
impl Vault {
    pub fn read(&self, _: &str) -> Result<String, ()> {
        Err(())
    }
    pub fn write(&self, _: &str, _: Option<&str>) -> Result<(), ()> {
        Err(())
    }
}

#[cfg(test)]
impl Vault {
    pub fn calls(&self) -> usize {
        self.calls.load(std::sync::atomic::Ordering::SeqCst)
    }
    pub fn read(&self, slot: &str) -> Result<String, ()> {
        self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.entries.lock().unwrap().get(slot).cloned().ok_or(())
    }
    pub fn write(&self, slot: &str, password: Option<&str>) -> Result<(), ()> {
        self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if self.deny_writes.load(std::sync::atomic::Ordering::SeqCst) {
            return Err(());
        }
        let mut entries = self.entries.lock().unwrap();
        if let Some(p) = password {
            entries.insert(slot.into(), p.into());
        } else {
            entries.remove(slot);
        }
        Ok(())
    }
}
