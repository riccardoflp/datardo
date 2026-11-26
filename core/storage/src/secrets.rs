//! The secret storage (connection.secrets; security, "Secrets"): `secrets.json`, each value encrypted with a key the
//! system's keychain holds and written in base64. With no keychain nothing is written: the secrets stay in memory until
//! Datardo quits (D26, Q16). A value that cannot be decrypted reads as missing.
//!
//! Version 2 of the file is the Rust application's: its values are encrypted by [`crate::keychain::KeychainCipher`],
//! which the Electron application cannot read. Version 1 is the Electron application's, each value encrypted by
//! Electron's `safeStorage`; its migration moves those values, as they are, under `electron`, where
//! [`SecretStorage::import_electron`] reads them once (Q148): what it reads is encrypted again under `values`, what it
//! cannot read stays under `electron`, kept but missing, and the connection asks for it again.
//!
//! Ported from `src/storage/secrets.ts`.

use crate::electron::{ElectronScheme, decrypt_electron_value};
use crate::js;
use crate::secret::Secret;
use crate::store::{Found, Migration, Store, StoredFile, Unreadable};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use datardo_shared::json::{Json, JsonObject};
use std::collections::HashMap;
use std::fmt;
use std::io;
use std::path::Path;
use std::time::Instant;

/// Why a secret could not be encrypted.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct CipherError(pub String);

impl fmt::Display for CipherError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for CipherError {}

/// What encrypts the secrets: the keychain's key in the application, a fake in tests.
pub trait SecretCipher: Send + Sync {
    /// Whether a keychain encrypts: false with no keychain.
    fn is_available(&self) -> bool;
    /// The secret encrypted.
    ///
    /// # Errors
    /// When it cannot be encrypted.
    fn encrypt(&self, secret: &Secret) -> Result<Vec<u8>, CipherError>;
    /// The secret, or `None` when the value cannot be decrypted.
    fn decrypt(&self, bytes: &[u8]) -> Option<Secret>;
}

/// What `secrets.json` holds: each key's encrypted value in base64.
#[derive(Clone, PartialEq, Default)]
pub struct SecretsFile {
    /// The values encrypted with the keychain's key, by key.
    pub values: JsonObject,
    /// The values of the Electron application not read yet, as `safeStorage` encrypted them, by key.
    pub electron: JsonObject,
}

impl fmt::Debug for SecretsFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Only the keys: even encrypted, the values stay out of logs.
        f.debug_struct("SecretsFile")
            .field("values", &self.values.keys().collect::<Vec<_>>())
            .field("electron", &self.electron.keys().collect::<Vec<_>>())
            .finish()
    }
}

fn strings_of(value: Option<&Json>, what: &str) -> Result<JsonObject, Unreadable> {
    match value {
        None => Ok(JsonObject::new()),
        Some(Json::Object(values)) => {
            Ok(values.iter().filter(|(_, value)| value.is_string()).map(|(k, v)| (k.clone(), v.clone())).collect())
        }
        Some(_) => Err(Unreadable(format!("{what} is not an object."))),
    }
}

/// From the Electron application's file to the Rust application's: the values encrypted by `safeStorage` move under
/// `electron`, as they are, to be read once.
fn electron_values_aside(old: JsonObject) -> JsonObject {
    let mut new = JsonObject::new();
    new.insert("values".to_owned(), Json::Object(JsonObject::new()));
    new.insert("electron".to_owned(), old.get("values").cloned().unwrap_or_else(|| Json::Object(JsonObject::new())));
    new
}

/// The kind of file `secrets.json` is.
#[derive(Clone, Copy, Debug, Default)]
pub struct SecretsFileKind;

impl StoredFile for SecretsFileKind {
    type Value = SecretsFile;

    fn path(&self) -> String {
        "secrets.json".to_owned()
    }

    fn holds(&self) -> &'static str {
        "The passwords"
    }

    fn version(&self) -> u64 {
        2
    }

    fn migration(&self, from: u64) -> Option<Migration> {
        (from == 1).then_some(electron_values_aside as Migration)
    }

    fn empty(&self) -> SecretsFile {
        SecretsFile::default()
    }

    fn read(&self, object: &JsonObject) -> Result<SecretsFile, Unreadable> {
        Ok(SecretsFile {
            values: strings_of(object.get("values"), "values")?,
            electron: strings_of(object.get("electron"), "electron")?,
        })
    }

    fn write(&self, value: &SecretsFile) -> JsonObject {
        let mut object = JsonObject::new();
        object.insert("values".to_owned(), Json::Object(value.values.clone()));
        if !value.electron.is_empty() {
            object.insert("electron".to_owned(), Json::Object(value.electron.clone()));
        }
        object
    }
}

/// What reading the Electron application's secrets found: the keys read, and those that could not be.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct ElectronImported {
    /// The keys whose values were read and encrypted again with the keychain's key.
    pub read: Vec<String>,
    /// The keys whose values could not be read: their connections ask again.
    pub unread: Vec<String>,
}

/// The secrets of Datardo, by key: `connection/<id>/string`, `connection/<id>/options`, `mcp/token`.
pub struct SecretStorage {
    store: Store<SecretsFileKind>,
    memory: HashMap<String, Secret>,
    cipher: Box<dyn SecretCipher>,
    keychain: bool,
}

impl fmt::Debug for SecretStorage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SecretStorage")
            .field("saved", &self.keychain)
            .field("file", self.store.get())
            .field("memory", &self.memory.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

impl SecretStorage {
    /// Opens nothing yet: [`SecretStorage::load`] reads the file when a keychain encrypts.
    pub fn new(folder: &Path, cipher: Box<dyn SecretCipher>) -> Self {
        let keychain = cipher.is_available();
        Self { store: Store::new(folder, SecretsFileKind), memory: HashMap::new(), cipher, keychain }
    }

    /// Whether the secrets are saved: false when no keychain is available, and they live in memory.
    pub fn is_saved(&self) -> bool {
        self.keychain
    }

    /// Reads the file; with no keychain, reads nothing and says the file is missing.
    ///
    /// # Errors
    /// As [`Store::load`].
    pub fn load(&mut self) -> io::Result<Found> {
        if self.keychain { self.store.load() } else { Ok(Found::Missing) }
    }

    /// Whether values of the Electron application wait to be read.
    pub fn has_electron_values(&self) -> bool {
        self.keychain && !self.store.get().electron.is_empty()
    }

    /// Reads once the values the Electron application kept (Q148), with what decrypts them on this system
    /// ([`crate::electron::electron_scheme`]). Each value read is encrypted again with the keychain's key; one that
    /// cannot be read stays as it is, and reads as missing. Nothing is done with no keychain or a file of a newer
    /// version.
    pub fn import_electron(&mut self, scheme: &ElectronScheme) -> ElectronImported {
        let mut imported = ElectronImported::default();
        if !self.keychain || !self.store.is_writable() {
            return imported;
        }
        let mut file = self.store.get().clone();
        for (key, value) in &self.store.get().electron {
            let secret = value
                .as_str()
                .and_then(|text| STANDARD.decode(text).ok())
                .and_then(|bytes| decrypt_electron_value(&bytes, scheme))
                .and_then(|secret| self.cipher.encrypt(&secret).ok());
            match secret {
                Some(encrypted) => {
                    file.electron.shift_remove(key);
                    file.values.insert(key.clone(), Json::from(STANDARD.encode(encrypted)));
                    imported.read.push(key.clone());
                }
                None => imported.unread.push(key.clone()),
            }
        }
        if !imported.read.is_empty() {
            js::order_keys(&mut file.values);
            self.store.set(file);
        }
        imported
    }

    /// A secret, or `None` when there is none or it cannot be decrypted.
    pub fn get(&self, key: &str) -> Option<Secret> {
        if !self.keychain {
            return self.memory.get(key).cloned();
        }
        let bytes = STANDARD.decode(self.store.get().values.get(key)?.as_str()?).ok()?;
        // The keychain's key changed: the value is lost, and the connection asks for it again.
        self.cipher.decrypt(&bytes)
    }

    /// Whether a secret is kept under the key, even one that cannot be decrypted.
    pub fn has(&self, key: &str) -> bool {
        if !self.keychain {
            return self.memory.contains_key(key);
        }
        let file = self.store.get();
        file.values.contains_key(key) || file.electron.contains_key(key)
    }

    /// Keeps a secret; `Ok(false)` when the file is of a newer version and cannot be written.
    ///
    /// # Errors
    /// When the secret cannot be encrypted.
    pub fn set(&mut self, key: &str, secret: Secret) -> Result<bool, CipherError> {
        if !self.keychain {
            self.memory.insert(key.to_owned(), secret);
            return Ok(true);
        }
        if !self.store.is_writable() {
            return Ok(false);
        }
        let encrypted = STANDARD.encode(self.cipher.encrypt(&secret)?);
        let mut file = self.store.get().clone();
        file.values.insert(key.to_owned(), Json::from(encrypted));
        js::order_keys(&mut file.values);
        file.electron.shift_remove(key);
        Ok(self.store.set(file))
    }

    /// Deletes the secrets whose keys are given; false when the file is of a newer version and cannot be written.
    pub fn delete(&mut self, keys: &[&str]) -> bool {
        if !self.keychain {
            for key in keys {
                self.memory.remove(*key);
            }
            return true;
        }
        let file = self.store.get();
        if !keys.iter().any(|key| file.values.contains_key(*key) || file.electron.contains_key(*key)) {
            return true;
        }
        let mut file = file.clone();
        for key in keys {
            file.values.shift_remove(*key);
            file.electron.shift_remove(*key);
        }
        self.store.set(file)
    }

    /// Writes what is waiting when the delay has passed since the last change; see [`Store::write_if_due`].
    ///
    /// # Errors
    /// As [`Store::write_if_due`].
    pub fn write_if_due(&mut self, now: Instant) -> io::Result<bool> {
        if self.keychain { self.store.write_if_due(now) } else { Ok(false) }
    }

    /// Writes what is waiting to be written: at quit.
    ///
    /// # Errors
    /// As [`Store::flush`].
    pub fn flush(&mut self) -> io::Result<()> {
        if self.keychain { self.store.flush() } else { Ok(()) }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::store::testing::*;
    use serde_json::json;

    /// A cipher whose key is one byte: enough to see that nothing is written in clear text.
    pub(crate) struct FakeCipher {
        pub(crate) available: bool,
        pub(crate) key: u8,
    }

    impl SecretCipher for FakeCipher {
        fn is_available(&self) -> bool {
            self.available
        }
        fn encrypt(&self, secret: &Secret) -> Result<Vec<u8>, CipherError> {
            Ok(secret.expose().bytes().map(|byte| byte ^ self.key).collect())
        }
        fn decrypt(&self, bytes: &[u8]) -> Option<Secret> {
            let text = String::from_utf8(bytes.iter().map(|byte| byte ^ self.key).collect()).ok()?;
            (text.starts_with("mongodb://") || text.starts_with('{')).then(|| Secret::new(text))
        }
    }

    pub(crate) fn fake(available: bool, key: u8) -> Box<dyn SecretCipher> {
        Box::new(FakeCipher { available, key })
    }

    const SECRET: &str = "mongodb://ada:s3cret@db1:27017";

    fn secret() -> Secret {
        Secret::from(SECRET)
    }

    fn exposed(secret: Option<Secret>) -> Option<String> {
        secret.map(|secret| secret.expose().to_owned())
    }

    mod the_secret_storage {
        use super::*;

        #[test]
        fn writes_each_value_encrypted_in_base64_and_reads_it_back() {
            let folder = folder();
            let mut storage = SecretStorage::new(folder.path(), fake(true, 7));
            storage.load().unwrap();
            assert_eq!(storage.set("connection/c-1/string", secret()), Ok(true));
            storage.flush().unwrap();
            let text = read(&folder.path().join("secrets.json"));
            assert!(!text.contains("s3cret"));
            let written: Json = serde_json::from_str(&text).unwrap();
            assert_eq!(written["version"], json!(2));
            assert!(written["values"]["connection/c-1/string"].is_string());
            let mut again = SecretStorage::new(folder.path(), fake(true, 7));
            again.load().unwrap();
            assert_eq!(exposed(again.get("connection/c-1/string")).as_deref(), Some(SECRET));
            assert!(again.is_saved());
        }

        #[test]
        fn a_value_that_cannot_be_decrypted_reads_as_missing() {
            let folder = folder();
            let mut storage = SecretStorage::new(folder.path(), fake(true, 7));
            storage.load().unwrap();
            storage.set("connection/c-1/string", secret()).unwrap();
            storage.flush().unwrap();
            let mut other_key = SecretStorage::new(folder.path(), fake(true, 9));
            other_key.load().unwrap();
            assert!(other_key.has("connection/c-1/string"));
            assert!(other_key.get("connection/c-1/string").is_none());
        }

        #[test]
        fn deletes_the_values_of_a_connection() {
            let folder = folder();
            let mut storage = SecretStorage::new(folder.path(), fake(true, 7));
            storage.load().unwrap();
            storage.set("connection/c-1/string", secret()).unwrap();
            storage.set("connection/c-1/options", Secret::from(r#"{"keyPassword":"k"}"#)).unwrap();
            storage.set("mcp/token", Secret::from(r#"{"token":"t"}"#)).unwrap();
            storage.delete(&["connection/c-1/string", "connection/c-1/options"]);
            storage.flush().unwrap();
            let values = json(&folder.path().join("secrets.json"))["values"].clone();
            assert_eq!(values.as_object().unwrap().keys().collect::<Vec<_>>(), ["mcp/token"]);
        }

        #[test]
        fn with_no_keychain_keeps_the_secrets_in_memory_and_writes_no_file_r14_2() {
            let folder = folder();
            let path = folder.path().join("secrets.json");
            put(&path, r#"{"version":1,"values":{"connection/c-1/string":"AAAA"}}"#);
            let mut storage = SecretStorage::new(folder.path(), fake(false, 7));
            assert_eq!(storage.load().unwrap(), Found::Missing);
            assert!(!storage.is_saved());
            assert!(storage.get("connection/c-1/string").is_none());
            storage.set("connection/c-2/string", secret()).unwrap();
            assert_eq!(exposed(storage.get("connection/c-2/string")).as_deref(), Some(SECRET));
            storage.flush().unwrap();
            assert!(!read(&path).contains("s3cret"));
            assert_eq!(names(folder.path()), ["secrets.json"]);
            storage.delete(&["connection/c-2/string"]);
            assert!(storage.get("connection/c-2/string").is_none());
        }

        #[test]
        fn a_file_of_a_newer_version_is_read_and_never_written() {
            let folder = folder();
            let path = folder.path().join("secrets.json");
            let mut writer = SecretStorage::new(folder.path(), fake(true, 7));
            writer.load().unwrap();
            writer.set("connection/c-1/string", secret()).unwrap();
            writer.flush().unwrap();
            put(&path, read(&path).replace("\"version\": 2", "\"version\": 3"));
            let mut storage = SecretStorage::new(folder.path(), fake(true, 7));
            assert_eq!(storage.load().unwrap(), Found::Newer { version: 3 });
            assert_eq!(exposed(storage.get("connection/c-1/string")).as_deref(), Some(SECRET));
            assert_eq!(storage.set("connection/c-1/string", Secret::from("mongodb://other")), Ok(false));
        }
    }

    #[test]
    fn never_prints_a_secret_or_a_value() {
        let folder = folder();
        let mut storage = SecretStorage::new(folder.path(), fake(false, 7));
        storage.set("connection/c-1/string", secret()).unwrap();
        let printed = format!("{storage:?}");
        assert!(!printed.contains("s3cret"), "{printed}");
        assert!(printed.contains("connection/c-1/string"));
    }

    mod the_secrets_of_the_electron_application {
        //! The file recorded at version 1 (`test/fixtures/stored/secrets/v1/secrets.json`) is as the Electron
        //! application writes it on Linux: `connection/c-1/*` in `v11` with the secret service's password
        //! `dGVzdC1zYWZlLXN0b3JhZ2U=`, `connection/c-2/string` in `v10`, and `mcp/token` in `v11` with another
        //! password, which cannot be read.

        use super::*;
        use crate::electron::ElectronScheme;
        use crate::keychain::KeychainCipher;
        use zeroize::Zeroizing;

        fn recorded() -> String {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../test/fixtures/stored/secrets/v1/secrets.json");
            read(&path)
        }

        fn keychain() -> Box<dyn SecretCipher> {
            Box::new(KeychainCipher::with_key(Zeroizing::new([3; 32])))
        }

        fn scheme() -> ElectronScheme {
            ElectronScheme::Linux { password: Some(Secret::from("dGVzdC1zYWZlLXN0b3JhZ2U=")) }
        }

        #[test]
        fn migrates_the_file_recorded_at_version_1_keeping_it_aside_and_its_values_unread_until_imported() {
            let folder = folder();
            put(&folder.path().join("secrets.json"), recorded());
            let mut storage = SecretStorage::new(folder.path(), keychain());
            assert_eq!(storage.load().unwrap(), Found::Older { version: 1 });
            assert_eq!(read(&folder.path().join("secrets.v1.bak")), recorded());
            assert!(storage.has_electron_values());
            assert!(storage.has("connection/c-1/string"));
            assert!(storage.get("connection/c-1/string").is_none());
        }

        #[test]
        fn reads_once_what_it_can_and_keeps_what_it_cannot_as_missing() {
            let folder = folder();
            put(&folder.path().join("secrets.json"), recorded());
            let mut storage = SecretStorage::new(folder.path(), keychain());
            storage.load().unwrap();
            let imported = storage.import_electron(&scheme());
            assert_eq!(imported.read, ["connection/c-1/string", "connection/c-1/options", "connection/c-2/string"]);
            assert_eq!(imported.unread, ["mcp/token"]);
            storage.flush().unwrap();
            let written = json(&folder.path().join("secrets.json"));
            assert_eq!(written["version"], json!(2));
            assert_eq!(written["electron"], json!({ "mcp/token": "djExyunqoKN47odrqlgUIRkC3w==" }));
            let text = read(&folder.path().join("secrets.json"));
            assert!(!text.contains("s3cret") && !text.contains("keyPassword"));
            let mut again = SecretStorage::new(folder.path(), keychain());
            assert_eq!(again.load().unwrap(), Found::Current);
            assert_eq!(exposed(again.get("connection/c-1/string")).as_deref(), Some(SECRET));
            assert_eq!(exposed(again.get("connection/c-1/options")).as_deref(), Some(r#"{"keyPassword":"k"}"#));
            assert_eq!(exposed(again.get("connection/c-2/string")).as_deref(), Some(SECRET));
            assert!(again.has("mcp/token") && again.get("mcp/token").is_none());
            assert_eq!(again.import_electron(&scheme()).read, Vec::<String>::new());
            again.set("mcp/token", Secret::from(r#"{"token":"t"}"#)).unwrap();
            assert!(!again.has_electron_values());
        }
    }
}
