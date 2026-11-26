//! The secret storage kept open (connection.secrets; security, "Secrets"): `secrets.json` behind a lock, written as the
//! other stores are, and read once for what the Electron application kept (Q148). Secrets are read here and given to
//! the engines only; none is ever logged or sent to the window (R14.3).

use crate::stores::{Flushable, WriteFailed, lock};
use datardo_storage::Found;
use datardo_storage::Secret;
use datardo_storage::electron::ElectronScheme;
use datardo_storage::secrets::{CipherError, ElectronImported, SecretCipher, SecretStorage};
use std::io;
use std::path::Path;
use std::sync::Mutex;
use std::time::Instant;

/// The secret storage, and what says that it could not be written.
pub struct SecretsKept {
    storage: Mutex<SecretStorage>,
    on_failure: WriteFailed,
}

impl SecretsKept {
    /// The secret storage of a data folder, encrypted with `cipher`; nothing read yet.
    #[must_use]
    pub fn new(folder: &Path, cipher: Box<dyn SecretCipher>) -> Self {
        Self { storage: Mutex::new(SecretStorage::new(folder, cipher)), on_failure: Box::new(|_| {}) }
    }

    /// The same storage, saying with `on_failure` that it could not be written.
    #[must_use]
    pub fn with_failure(self, on_failure: WriteFailed) -> Self {
        Self { on_failure, ..self }
    }

    /// Reads `secrets.json`.
    ///
    /// # Errors
    /// As [`SecretStorage::load`].
    pub fn load(&self) -> io::Result<Found> {
        lock(&self.storage).load()
    }

    /// Whether the secrets are saved: false with no keychain, when they live in memory.
    pub fn is_saved(&self) -> bool {
        lock(&self.storage).is_saved()
    }

    /// Reads once what the Electron application kept, when something waits to be read.
    pub fn import_electron(&self, scheme: impl FnOnce() -> ElectronScheme) -> Option<ElectronImported> {
        let mut storage = lock(&self.storage);
        storage.has_electron_values().then(|| storage.import_electron(&scheme()))
    }

    /// A secret.
    pub fn get(&self, key: &str) -> Option<Secret> {
        lock(&self.storage).get(key)
    }

    /// Keeps a secret; `Ok(false)` for a file of a newer version.
    ///
    /// # Errors
    /// When it cannot be encrypted.
    pub fn set(&self, key: &str, secret: Secret) -> Result<bool, CipherError> {
        lock(&self.storage).set(key, secret)
    }

    /// Deletes secrets; false for a file of a newer version.
    pub fn delete(&self, keys: &[&str]) -> bool {
        lock(&self.storage).delete(keys)
    }
}

impl Flushable for SecretsKept {
    fn write_if_due(&self, now: Instant) -> io::Result<()> {
        lock(&self.storage).write_if_due(now).map(|_| ())
    }

    fn flush(&self) -> io::Result<()> {
        lock(&self.storage).flush()
    }

    fn failed(&self, error: &io::Error) {
        (self.on_failure)(error);
    }
}
