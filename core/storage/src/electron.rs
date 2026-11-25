//! Reading once the secrets the Electron application kept (Q148; D77, D79): each value of its `secrets.json` was
//! encrypted by Electron's `safeStorage`, which is Chromium's `OSCrypt`:
//!
//! - **Linux**: `v10` with AES-128-CBC, its key PBKDF2-HMAC-SHA1 of `peanuts` (no keychain), or `v11` with the key
//!   PBKDF2-HMAC-SHA1 of the password the secret service keeps for the application (`xdg:schema`
//!   `chrome_libsecret_os_crypt_password_v2`, `application` the application's name, `Datardo`); salt `saltysalt`, one
//!   iteration, 16 bytes; the IV is 16 spaces, the padding PKCS#7.
//! - **macOS**: `v10` with AES-128-CBC, its key PBKDF2-HMAC-SHA1 of the password the Keychain keeps under the service
//!   `Datardo Safe Storage` and the account `Datardo`, 1003 iterations; the same salt, IV and padding.
//! - **Windows**: `v10`, then a nonce of 12 bytes, the ciphertext and a tag of 16 bytes, AES-256-GCM with the key of
//!   `os_crypt.encrypted_key` in Chromium's `Local State` (base64 of `DPAPI` and a DPAPI blob of the user). A value
//!   without the prefix is a DPAPI blob itself.
//!
//! The decryption is pure ([`import_electron_secrets`], [`decrypt_electron_value`]); what it needs from the system is
//! read by [`electron_scheme`], once, where the application decides (the Keychain of macOS may ask the user).

use crate::secret::Secret;
use aes::{Aes128, Aes256};
use aes_gcm::AesGcm;
use aes_gcm::aead::array::Array;
use aes_gcm::aead::consts::U12;
use aes_gcm::aead::{Aead as _, KeyInit as _};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use cbc::cipher::block_padding::Pkcs7;
use cbc::cipher::{BlockModeDecrypt as _, KeyIvInit as _};
use datardo_shared::json::{Json, JsonObject};
use sha1::Sha1;
use std::fmt;
use std::path::Path;
use zeroize::Zeroizing;

/// The name Electron knows Datardo by (`productName`): the secret service's `application` and the Keychain's account.
pub const ELECTRON_APP_NAME: &str = "Datardo";

/// The schema of the password Chromium keeps in the secret service.
pub const LIBSECRET_SCHEMA: &str = "chrome_libsecret_os_crypt_password_v2";

const SALT: &[u8] = b"saltysalt";
const IV: [u8; 16] = [b' '; 16];
const LINUX_ITERATIONS: u32 = 1;
const MAC_ITERATIONS: u32 = 1003;

/// What decrypts the Electron application's values on one system.
#[derive(Clone)]
pub enum ElectronScheme {
    /// Linux: `v10` needs nothing; `v11` needs the secret service's password.
    Linux {
        /// The password of the secret service, when it could be read.
        password: Option<Secret>,
    },
    /// macOS: the Keychain's password.
    MacOs {
        /// The password of the Keychain, when it could be read.
        password: Option<Secret>,
    },
    /// Windows: the AES-256-GCM key of `Local State`, unprotected by DPAPI.
    Windows {
        /// The key, when it could be read.
        key: Option<Zeroizing<Vec<u8>>>,
    },
}

impl fmt::Debug for ElectronScheme {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (name, found) = match self {
            Self::Linux { password } => ("Linux", password.is_some()),
            Self::MacOs { password } => ("MacOs", password.is_some()),
            Self::Windows { key } => ("Windows", key.is_some()),
        };
        f.debug_struct(name).field("found", &found).finish()
    }
}

/// What reading the values found: each key read with its secret, and the keys that could not be read.
#[derive(Debug, Default)]
pub struct ElectronImport {
    /// The secrets read, by key, in the order of the file.
    pub read: Vec<(String, Secret)>,
    /// The keys whose values could not be read: their connections ask again.
    pub unread: Vec<String>,
}

fn key_of(password: &[u8], iterations: u32) -> Zeroizing<[u8; 16]> {
    let mut key = Zeroizing::new([0; 16]);
    pbkdf2::pbkdf2_hmac::<Sha1>(password, SALT, iterations, key.as_mut_slice());
    key
}

fn cbc_decrypt(key: &[u8; 16], ciphertext: &[u8]) -> Option<Secret> {
    let decryptor = cbc::Decryptor::<Aes128>::new(key.into(), &IV.into());
    Secret::from_utf8(decryptor.decrypt_padded_vec::<Pkcs7>(ciphertext).ok()?)
}

fn gcm_decrypt(key: &[u8], data: &[u8]) -> Option<Secret> {
    let cipher = AesGcm::<Aes256, U12>::new_from_slice(key).ok()?;
    let (nonce, sealed) = data.split_at_checked(12)?;
    let nonce: Array<u8, U12> = Array::try_from(nonce).ok()?;
    Secret::from_utf8(cipher.decrypt(&nonce, sealed).ok()?)
}

/// One value of the Electron application, as `safeStorage` encrypted it, decrypted; `None` when it cannot be.
#[must_use]
pub fn decrypt_electron_value(bytes: &[u8], scheme: &ElectronScheme) -> Option<Secret> {
    let (prefix, rest) = bytes.split_at_checked(3)?;
    match (scheme, prefix) {
        (ElectronScheme::Linux { .. }, b"v10") => cbc_decrypt(&key_of(b"peanuts", LINUX_ITERATIONS), rest),
        (ElectronScheme::Linux { password }, b"v11") => {
            let with_password = password
                .as_ref()
                .and_then(|password| cbc_decrypt(&key_of(password.expose().as_bytes(), LINUX_ITERATIONS), rest));
            // Chromium also reads `v11` with the key of an empty password, which it used while the keyring did not
            // answer.
            with_password.or_else(|| cbc_decrypt(&key_of(b"", LINUX_ITERATIONS), rest))
        }
        (ElectronScheme::MacOs { password: Some(password) }, b"v10") => {
            cbc_decrypt(&key_of(password.expose().as_bytes(), MAC_ITERATIONS), rest)
        }
        (ElectronScheme::Windows { key: Some(key) }, b"v10") => gcm_decrypt(key, rest),
        (ElectronScheme::Windows { .. }, _) => dpapi_decrypt(bytes),
        _ => None,
    }
}

/// Reads the values of the Electron application's `secrets.json` (each in base64, as it wrote them), by key.
#[must_use]
pub fn import_electron_secrets(values: &JsonObject, scheme: &ElectronScheme) -> ElectronImport {
    let mut import = ElectronImport::default();
    for (key, value) in values {
        let secret = value
            .as_str()
            .and_then(|text| STANDARD.decode(text).ok())
            .and_then(|bytes| decrypt_electron_value(&bytes, scheme));
        match secret {
            Some(secret) => import.read.push((key.clone(), secret)),
            None => import.unread.push(key.clone()),
        }
    }
    import
}

/// The key of `Local State`'s `os_crypt.encrypted_key` as DPAPI protected it: the bytes after `DPAPI`.
#[must_use]
pub fn protected_local_state_key(local_state: &str) -> Option<Vec<u8>> {
    let state: Json = serde_json::from_str(local_state).ok()?;
    let encrypted = STANDARD.decode(state.get("os_crypt")?.get("encrypted_key")?.as_str()?).ok()?;
    encrypted.strip_prefix(b"DPAPI").map(<[u8]>::to_vec)
}

/// Where Electron kept `Local State`: in its session's folder, `chromium/`, or in the data folder itself.
#[cfg_attr(not(windows), allow(dead_code))]
fn local_state(data_folder: &Path) -> Option<String> {
    [data_folder.join("chromium").join("Local State"), data_folder.join("Local State")]
        .iter()
        .find_map(|path| std::fs::read_to_string(path).ok())
}

#[cfg(windows)]
fn dpapi_decrypt(bytes: &[u8]) -> Option<Secret> {
    let plain = windows_dpapi::decrypt_data(bytes, windows_dpapi::Scope::User, None).ok()?;
    Secret::from_utf8(plain)
}

#[cfg(not(windows))]
fn dpapi_decrypt(_bytes: &[u8]) -> Option<Secret> {
    None
}

/// What decrypts the Electron application's values on this system, read from the system: the secret service's
/// password on Linux, the Keychain's on macOS, `Local State`'s key on Windows. What cannot be read is `None`, and the
/// values that need it stay unread. `app_name` is [`ELECTRON_APP_NAME`] but in tests.
#[must_use]
pub fn electron_scheme(data_folder: &Path, app_name: &str) -> ElectronScheme {
    system_scheme(data_folder, app_name)
}

#[cfg(target_os = "macos")]
fn system_scheme(_data_folder: &Path, app_name: &str) -> ElectronScheme {
    let service = format!("{app_name} Safe Storage");
    let password = keyring::Entry::new(&service, app_name).and_then(|entry| entry.get_password()).ok().map(Secret::new);
    ElectronScheme::MacOs { password }
}

#[cfg(windows)]
fn system_scheme(data_folder: &Path, _app_name: &str) -> ElectronScheme {
    let key = local_state(data_folder)
        .and_then(|text| protected_local_state_key(&text))
        .and_then(|protected| windows_dpapi::decrypt_data(&protected, windows_dpapi::Scope::User, None).ok())
        .map(Zeroizing::new);
    ElectronScheme::Windows { key }
}

#[cfg(not(any(target_os = "macos", windows)))]
fn system_scheme(_data_folder: &Path, app_name: &str) -> ElectronScheme {
    ElectronScheme::Linux { password: secret_service_password(app_name) }
}

/// The password the secret service keeps for an Electron application, by its schema and its `application`.
#[cfg(not(any(target_os = "macos", windows)))]
fn secret_service_password(app_name: &str) -> Option<Secret> {
    use std::collections::HashMap;
    // Sets the secret service as the default store of `keyring_core`, once.
    keyring::Entry::store_status().as_ref().ok()?;
    let spec = HashMap::from([("xdg:schema", LIBSECRET_SCHEMA), ("application", app_name)]);
    let entries = keyring_core::Entry::search(&spec).ok()?;
    entries.iter().find_map(|entry| entry.get_secret().ok().and_then(Secret::from_utf8))
}

#[cfg(test)]
mod tests {
    //! Vectors made with Node's `crypto` by the algorithms above: passwords and keys chosen for the tests.

    use super::*;
    use serde_json::json;

    pub(crate) const LINUX_PASSWORD: &str = "dGVzdC1zYWZlLXN0b3JhZ2U=";
    const MAC_PASSWORD: &str = "mac-keychain-password";
    const CONNECTION: &str = "mongodb://ada:s3cret@db1:27017";

    fn bytes(base64: &str) -> Vec<u8> {
        STANDARD.decode(base64).unwrap()
    }

    fn exposed(secret: Option<Secret>) -> Option<String> {
        secret.map(|secret| secret.expose().to_owned())
    }

    fn linux(password: Option<&str>) -> ElectronScheme {
        ElectronScheme::Linux { password: password.map(Secret::from) }
    }

    #[test]
    fn reads_v10_on_linux_with_the_key_of_peanuts() {
        let value = bytes("djEwLxpEWSNb/BVIPSTeKU+lT4zALDOWjl0AmvrQIN1FL6U=");
        assert_eq!(exposed(decrypt_electron_value(&value, &linux(None))).as_deref(), Some(CONNECTION));
    }

    #[test]
    fn reads_v11_on_linux_with_the_password_of_the_secret_service_and_nothing_with_another() {
        let value = bytes("djEx+AA1mT5zl2WVNjmNPXp3MVtjAOkJ5A41uMIDu9tiIls=");
        assert_eq!(exposed(decrypt_electron_value(&value, &linux(Some(LINUX_PASSWORD)))).as_deref(), Some(CONNECTION));
        assert!(decrypt_electron_value(&value, &linux(Some("another-password"))).is_none());
        assert!(decrypt_electron_value(&value, &linux(None)).is_none());
    }

    #[test]
    fn reads_v11_on_linux_with_the_key_of_an_empty_password_as_chromium_does() {
        let value = bytes("djExvn44Xyr9o/PWRtLbbtI8VQ==");
        assert_eq!(exposed(decrypt_electron_value(&value, &linux(None))).as_deref(), Some("mongodb://empty"));
    }

    #[test]
    fn reads_v10_on_macos_with_the_password_of_the_keychain_and_1003_iterations() {
        let value = bytes("djEw6QsiO0N9sNe1PYwvIslBZ9W+0SNZ2cgg8vydVNZd/ns=");
        let scheme = ElectronScheme::MacOs { password: Some(Secret::from(MAC_PASSWORD)) };
        assert_eq!(exposed(decrypt_electron_value(&value, &scheme)).as_deref(), Some(CONNECTION));
        assert!(decrypt_electron_value(&value, &ElectronScheme::MacOs { password: None }).is_none());
        // The same value is not Linux's v10.
        assert!(decrypt_electron_value(&value, &linux(None)).is_none());
    }

    #[test]
    fn reads_v10_on_windows_with_the_aes_256_gcm_key_of_local_state() {
        let value = bytes("djEwZGVmZ2hpamtsbW5vMzm1AwC5N+1NFTCavkdQ3ynge94g5ziPh4zLOJ1vxd1/7R0=");
        let key: Vec<u8> = (0..32).collect();
        let scheme = ElectronScheme::Windows { key: Some(Zeroizing::new(key)) };
        assert_eq!(exposed(decrypt_electron_value(&value, &scheme)).as_deref(), Some(r#"{"keyPassword":"k"}"#));
        let mut tampered = value.clone();
        if let Some(last) = tampered.last_mut() {
            *last ^= 1;
        }
        assert!(decrypt_electron_value(&tampered, &scheme).is_none());
        let other = ElectronScheme::Windows { key: Some(Zeroizing::new(vec![9; 32])) };
        assert!(decrypt_electron_value(&value, &other).is_none());
    }

    #[test]
    fn finds_the_protected_key_of_local_state() {
        let state = json!({ "os_crypt": { "audit_enabled": true, "encrypted_key": STANDARD.encode(b"DPAPIblob") } });
        assert_eq!(protected_local_state_key(&state.to_string()), Some(b"blob".to_vec()));
        assert_eq!(protected_local_state_key(r#"{"os_crypt":{}}"#), None);
    }

    #[test]
    fn imports_what_it_can_read_and_names_what_it_cannot() {
        let values = json!({
            "connection/c-1/string": "djEx+AA1mT5zl2WVNjmNPXp3MVtjAOkJ5A41uMIDu9tiIls=",
            "connection/c-2/string": "djEwLxpEWSNb/BVIPSTeKU+lT4zALDOWjl0AmvrQIN1FL6U=",
            "mcp/token": "djExyunqoKN47odrqlgUIRkC3w==",
            "connection/c-3/string": "not base64 !"
        });
        let import = import_electron_secrets(values.as_object().unwrap(), &linux(Some(LINUX_PASSWORD)));
        let read: Vec<(&str, &str)> = import.read.iter().map(|(key, secret)| (key.as_str(), secret.expose())).collect();
        assert_eq!(read, [("connection/c-1/string", CONNECTION), ("connection/c-2/string", CONNECTION)]);
        assert_eq!(import.unread, ["mcp/token", "connection/c-3/string"]);
        assert!(!format!("{import:?}").contains("s3cret"));
        assert!(!format!("{:?}", linux(Some(LINUX_PASSWORD))).contains(LINUX_PASSWORD));
    }

    /// Reads, from the system, what decrypts the values of the Electron data folder that `DATARDO_ELECTRON_DATA`
    /// names, and says how many it reads, never what: run by hand with `--ignored` on each system.
    #[test]
    #[ignore = "reads the keychain of the system"]
    fn reads_the_values_of_an_electron_data_folder_on_this_system() {
        let Some(folder) = std::env::var_os("DATARDO_ELECTRON_DATA") else { return };
        let folder = std::path::PathBuf::from(folder);
        let scheme = electron_scheme(&folder, ELECTRON_APP_NAME);
        let file: Json = serde_json::from_str(&std::fs::read_to_string(folder.join("secrets.json")).unwrap()).unwrap();
        let values = file["values"].as_object().cloned().unwrap_or_default();
        let import = import_electron_secrets(&values, &scheme);
        println!("{scheme:?}: {} read, {} unread", import.read.len(), import.unread.len());
    }
}
