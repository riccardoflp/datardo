//! The cipher of the secret storage in the Rust application (D26, D79): AES-256-GCM with a key of 32 random bytes that
//! the system's keychain holds, through `keyring` (the Keychain on macOS, the Credential Manager on Windows, the secret
//! service on Linux). With no keychain, or one that does not answer, the cipher is not available: Datardo then keeps
//! the secrets in memory and writes none (D26 stands).
//!
//! A value is `dk1`, a nonce of 12 random bytes, the ciphertext and a tag of 16 bytes. It replaces
//! `src/main/secrets.ts`, whose `safeStorage` only the import of [`crate::electron`] still reads.

use crate::secret::Secret;
use crate::secrets::{CipherError, SecretCipher};
use aes_gcm::aead::array::Array;
use aes_gcm::aead::{Aead as _, KeyInit as _};
use aes_gcm::{Aes256Gcm, Nonce};
use std::fmt;
use zeroize::Zeroizing;

/// The keychain's service under which Datardo keeps the key of its secret storage.
pub const KEYCHAIN_SERVICE: &str = "Datardo";

/// The keychain's account of the key of the secret storage.
pub const KEYCHAIN_ACCOUNT: &str = "secret-storage";

/// The prefix of a value this cipher encrypted.
pub const PREFIX: &[u8] = b"dk1";

const KEY_SIZE: usize = 32;
const NONCE_SIZE: usize = 12;

/// The secret storage's cipher: the keychain's key, or none.
pub struct KeychainCipher {
    key: Option<Zeroizing<[u8; KEY_SIZE]>>,
}

impl fmt::Debug for KeychainCipher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeychainCipher").field("available", &self.key.is_some()).finish()
    }
}

/// Why the keychain gave no key.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct NoKeychain(pub String);

impl fmt::Display for NoKeychain {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for NoKeychain {}

impl KeychainCipher {
    /// The cipher with the key the keychain holds, made and kept there the first time. Not available when the system
    /// has no keychain, when it does not answer, or when what it holds is not a key: nothing is then replaced, so
    /// that a keychain that comes back still decrypts the file.
    #[must_use]
    pub fn open() -> Self {
        Self::from_keychain().map_or_else(|_| Self::unavailable(), Self::with_key)
    }

    /// The key the keychain holds, made and kept there the first time.
    ///
    /// # Errors
    /// When the system has no keychain, when it does not answer, or when what it holds is not a key.
    pub fn from_keychain() -> Result<Zeroizing<[u8; KEY_SIZE]>, NoKeychain> {
        let failed = |error: keyring::Error| NoKeychain(error.to_string());
        let entry = keyring::Entry::new(KEYCHAIN_SERVICE, KEYCHAIN_ACCOUNT).map_err(failed)?;
        match entry.get_secret() {
            Ok(bytes) => {
                let bytes = Zeroizing::new(bytes);
                let key: [u8; KEY_SIZE] = bytes
                    .as_slice()
                    .try_into()
                    .map_err(|_| NoKeychain("The keychain holds no key of the secret storage.".to_owned()))?;
                Ok(Zeroizing::new(key))
            }
            Err(keyring::Error::NoEntry) => {
                let mut key = Zeroizing::new([0; KEY_SIZE]);
                getrandom::fill(key.as_mut_slice()).map_err(|error| NoKeychain(error.to_string()))?;
                entry.set_secret(key.as_slice()).map_err(failed)?;
                Ok(key)
            }
            Err(error) => Err(failed(error)),
        }
    }

    /// The cipher with a key: the keychain's, or one of a test.
    #[must_use]
    pub fn with_key(key: Zeroizing<[u8; KEY_SIZE]>) -> Self {
        Self { key: Some(key) }
    }

    /// No keychain: the secrets stay in memory.
    #[must_use]
    pub fn unavailable() -> Self {
        Self { key: None }
    }

    fn cipher(&self) -> Option<Aes256Gcm> {
        Aes256Gcm::new_from_slice(self.key.as_ref()?.as_slice()).ok()
    }
}

impl SecretCipher for KeychainCipher {
    fn is_available(&self) -> bool {
        self.key.is_some()
    }

    fn encrypt(&self, secret: &Secret) -> Result<Vec<u8>, CipherError> {
        let cipher = self.cipher().ok_or_else(|| CipherError("No keychain encrypts the secrets.".to_owned()))?;
        let mut nonce = [0; NONCE_SIZE];
        getrandom::fill(&mut nonce).map_err(|error| CipherError(error.to_string()))?;
        let sealed = cipher
            .encrypt(&Nonce::from(nonce), secret.expose().as_bytes())
            .map_err(|_| CipherError("The secret could not be encrypted.".to_owned()))?;
        Ok([PREFIX, &nonce, &sealed].concat())
    }

    fn decrypt(&self, bytes: &[u8]) -> Option<Secret> {
        let rest = bytes.strip_prefix(PREFIX)?;
        let (nonce, sealed) = rest.split_at_checked(NONCE_SIZE)?;
        let nonce: Nonce<_> = Array::try_from(nonce).ok()?;
        Secret::from_utf8(self.cipher()?.decrypt(&nonce, sealed).ok()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cipher(byte: u8) -> KeychainCipher {
        KeychainCipher::with_key(Zeroizing::new([byte; KEY_SIZE]))
    }

    #[test]
    fn encrypts_with_a_new_nonce_each_time_and_decrypts_with_its_key_only() {
        let secret = Secret::from("mongodb://ada:s3cret@db1:27017");
        let one = cipher(1).encrypt(&secret).unwrap();
        let other = cipher(1).encrypt(&secret).unwrap();
        assert_ne!(one, other);
        assert!(one.starts_with(PREFIX));
        assert!(!String::from_utf8_lossy(&one).contains("s3cret"));
        assert_eq!(cipher(1).decrypt(&one).map(|secret| secret.expose().to_owned()), Some(secret.expose().to_owned()));
        assert!(cipher(2).decrypt(&one).is_none());
        assert!(cipher(1).decrypt(b"v11whatever").is_none());
    }

    #[test]
    fn without_a_keychain_is_not_available_and_encrypts_nothing() {
        let none = KeychainCipher::unavailable();
        assert!(!none.is_available());
        assert!(none.encrypt(&Secret::from("x")).is_err());
        assert_eq!(format!("{:?}", cipher(1)), "KeychainCipher { available: true }");
    }
}
