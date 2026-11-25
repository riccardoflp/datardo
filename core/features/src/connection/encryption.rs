//! Ported from `src/features/connection/encryption.ts`
//! Feature: connection.encryption — the passwords of an exported file encrypted as Compass's `encrypt.ts` does, so that
//! each reads the other's files: PBKDF2-SHA512 and AES-256-GCM, `base64(version ‖ salt ‖ IV ‖ tag ‖ ciphertext)`. The
//! primitives and the randomness are given: this module reads no source of randomness and calls no system.

use super::text::file_text;
use super::types::{FileProblem, file_problem};
use crate::javascript::{base64_decode, base64_encode};
use datardo_shared::text_units::is_js_space;
use std::collections::HashMap;

/// A text sealed with AES-256-GCM: its ciphertext and its 16-byte tag.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Sealed {
    /// The ciphertext.
    pub ciphertext: Vec<u8>,
    /// The tag.
    pub tag: Vec<u8>,
}

/// The primitives the main process gives: the system's crypto, or a fake in tests.
pub trait FileCrypto {
    /// PBKDF2 with SHA-512 of the passphrase and the salt, `length` bytes.
    fn pbkdf2(&self, passphrase: &[u8], salt: &[u8], iterations: u32, length: usize) -> Vec<u8>;
    /// AES-256-GCM with a 16-byte tag.
    fn seal(&self, key: &[u8], iv: &[u8], plaintext: &[u8]) -> Sealed;
    /// The plaintext, or `None` when the tag does not match.
    fn open(&self, key: &[u8], iv: &[u8], tag: &[u8], ciphertext: &[u8]) -> Option<Vec<u8>>;
    /// Random bytes: the salt and the IVs.
    fn random(&self, size: usize) -> Vec<u8>;
}

const VERSION: u32 = 0x0001;
const SALT_SIZE: usize = 16;
const IV_SIZE: usize = 16;
const TAG_SIZE: usize = 16;
const ITERATIONS: u32 = 100_000;
const KEY_SIZE: usize = 32;
const HEADER_SIZE: usize = 2 + SALT_SIZE + IV_SIZE + TAG_SIZE;

/// Base64 of bytes.
#[must_use]
pub fn to_base64(bytes: &[u8]) -> String {
    base64_encode(bytes)
}

/// Bytes of base64; `None` when it is not base64.
#[must_use]
pub fn from_base64(text: &str) -> Option<Vec<u8>> {
    let compact: String = text.chars().filter(|character| !is_js_space(*character)).collect();
    base64_decode(&compact)
}

/// Feature: connection.encryption — the values of one file encrypted with one salt, and so one key derivation, and a
/// new IV for each value, as Compass does.
#[must_use]
pub fn encrypt_secrets(texts: &[String], passphrase: &str, crypto: &dyn FileCrypto) -> Vec<String> {
    let salt = crypto.random(SALT_SIZE);
    let key = crypto.pbkdf2(passphrase.as_bytes(), &salt, ITERATIONS, KEY_SIZE);
    texts
        .iter()
        .map(|text| {
            let iv = crypto.random(IV_SIZE);
            let Sealed { ciphertext, tag } = crypto.seal(&key, &iv, text.as_bytes());
            let mut data = Vec::with_capacity(HEADER_SIZE + ciphertext.len());
            data.extend_from_slice(&[0x00, 0x01]);
            data.extend(fixed(&salt, SALT_SIZE));
            data.extend(fixed(&iv, IV_SIZE));
            data.extend(fixed(&tag, TAG_SIZE));
            data.extend_from_slice(&ciphertext);
            to_base64(&data)
        })
        .collect()
}

/// Bytes set into a place of `size` bytes, as `Uint8Array.set` does: zeros where the bytes are fewer.
fn fixed(bytes: &[u8], size: usize) -> Vec<u8> {
    let mut placed = vec![0; size];
    for (at, byte) in bytes.iter().take(size).enumerate() {
        if let Some(place) = placed.get_mut(at) {
            *place = *byte;
        }
    }
    placed
}

/// Feature: connection.encryption — decrypts the values of one file, deriving the key once per salt.
pub struct Decrypter<'a> {
    passphrase: String,
    crypto: &'a dyn FileCrypto,
    keys: HashMap<String, Vec<u8>>,
}

impl<'a> Decrypter<'a> {
    /// A decrypter of the values of a file, for a passphrase.
    #[must_use]
    pub fn new(passphrase: &str, crypto: &'a dyn FileCrypto) -> Self {
        Self { passphrase: passphrase.to_owned(), crypto, keys: HashMap::new() }
    }

    /// One value decrypted.
    ///
    /// # Errors
    ///
    /// The data is too short, of an unknown version, or the passphrase is wrong.
    pub fn decrypt(&mut self, text: &str) -> Result<String, FileProblem> {
        let data = from_base64(text).unwrap_or_default();
        if data.len() < HEADER_SIZE {
            return Err(file_problem(file_text::TOO_SHORT, false));
        }
        let found = (u32::from(data[0]) << 8) | u32::from(data[1]);
        if found != VERSION {
            return Err(file_problem(&file_text::unknown_version(found), false));
        }
        let salt = &data[2..2 + SALT_SIZE];
        let cached = to_base64(salt);
        let key = match self.keys.get(&cached) {
            Some(key) => key.clone(),
            None => {
                let key = self.crypto.pbkdf2(self.passphrase.as_bytes(), salt, ITERATIONS, KEY_SIZE);
                self.keys.insert(cached, key.clone());
                key
            }
        };
        let iv = &data[2 + SALT_SIZE..2 + SALT_SIZE + IV_SIZE];
        let tag = &data[2 + SALT_SIZE + IV_SIZE..HEADER_SIZE];
        match self.crypto.open(&key, iv, tag, &data[HEADER_SIZE..]) {
            None => Err(file_problem(file_text::WRONG_PASSPHRASE, true)),
            Some(plaintext) => Ok(String::from_utf8_lossy(&plaintext).into_owned()),
        }
    }
}

/// Feature: connection.encryption — one value decrypted, or why it cannot be.
///
/// # Errors
///
/// Why it cannot be.
pub fn decrypt_secrets(data: &str, passphrase: &str, crypto: &dyn FileCrypto) -> Result<String, FileProblem> {
    Decrypter::new(passphrase, crypto).decrypt(data)
}

#[cfg(test)]
pub(crate) mod fake {
    //! A crypto for the tests: a key derived from the passphrase and the salt by mixing their bytes, a stream of the
    //! key and the IV for the cipher, a tag of the key and the ciphertext; random bytes counted from a seed.

    use super::{FileCrypto, Sealed};
    use std::cell::Cell;

    /// The fake crypto.
    pub(crate) struct FakeCrypto {
        next: Cell<u8>,
    }

    impl FakeCrypto {
        pub(crate) fn new() -> Self {
            Self { next: Cell::new(1) }
        }
    }

    fn mix(parts: &[&[u8]], length: usize) -> Vec<u8> {
        let mut state: u32 = 2_166_136_261;
        (0..length)
            .map(|at| {
                for part in parts {
                    for byte in *part {
                        state = (state ^ u32::from(*byte)).wrapping_mul(16_777_619);
                    }
                }
                state = (state ^ u32::try_from(at).unwrap_or(0)).wrapping_mul(16_777_619);
                state.to_le_bytes()[0]
            })
            .collect()
    }

    impl FileCrypto for FakeCrypto {
        fn pbkdf2(&self, passphrase: &[u8], salt: &[u8], _iterations: u32, length: usize) -> Vec<u8> {
            mix(&[passphrase, salt], length)
        }

        fn seal(&self, key: &[u8], iv: &[u8], plaintext: &[u8]) -> Sealed {
            let stream = mix(&[key, iv], plaintext.len());
            let ciphertext: Vec<u8> = plaintext.iter().zip(stream).map(|(byte, mask)| byte ^ mask).collect();
            let tag = mix(&[key, &ciphertext], 16);
            Sealed { ciphertext, tag }
        }

        fn open(&self, key: &[u8], iv: &[u8], tag: &[u8], ciphertext: &[u8]) -> Option<Vec<u8>> {
            if mix(&[key, ciphertext], 16) != tag {
                return None;
            }
            let stream = mix(&[key, iv], ciphertext.len());
            Some(ciphertext.iter().zip(stream).map(|(byte, mask)| byte ^ mask).collect())
        }

        fn random(&self, size: usize) -> Vec<u8> {
            (0..size)
                .map(|_| {
                    let byte = self.next.get();
                    self.next.set(byte.wrapping_add(1));
                    byte
                })
                .collect()
        }
    }
}

#[cfg(test)]
mod connection_encryption {
    use super::fake::FakeCrypto;
    use super::*;

    #[test]
    fn uses_one_salt_per_file_and_a_new_iv_per_value() {
        let crypto = FakeCrypto::new();
        let values = encrypt_secrets(&["a".to_owned(), "b".to_owned()], "phrase", &crypto);
        let one = values.first().and_then(|value| from_base64(value)).unwrap_or_default();
        let two = values.get(1).and_then(|value| from_base64(value)).unwrap_or_default();
        assert_eq!(one[2..18], two[2..18]);
        assert_ne!(one[18..34], two[18..34]);
        assert_eq!(decrypt_secrets(&values[1], "phrase", &crypto), Ok("b".to_owned()));
    }

    #[test]
    fn refuses_data_too_short_or_of_another_version() {
        let crypto = FakeCrypto::new();
        assert_eq!(
            decrypt_secrets("AAE=", "p", &crypto).map_err(|problem| problem.problem),
            Err("The encrypted data is too short".to_owned())
        );
        let values = encrypt_secrets(&["a".to_owned()], "p", &crypto);
        let mut bytes = values.first().and_then(|value| from_base64(value)).unwrap_or_default();
        bytes[1] = 2;
        assert_eq!(
            decrypt_secrets(&to_base64(&bytes), "p", &crypto).map_err(|problem| problem.problem),
            Err("Unknown encrypted data version: 0x2".to_owned())
        );
    }

    #[test]
    fn refuses_a_wrong_passphrase() {
        let crypto = FakeCrypto::new();
        let values = encrypt_secrets(&["{\"secrets\":{\"password\":\"pw\"}}".to_owned()], "phrase", &crypto);
        assert_eq!(
            decrypt_secrets(&values[0], "phrase", &crypto),
            Ok("{\"secrets\":{\"password\":\"pw\"}}".to_owned())
        );
        let wrong = decrypt_secrets(&values[0], "wrong", &crypto);
        assert_eq!(
            datardo_shared::json::to_json(&wrong.err()),
            serde_json::json!({ "kind": "problem", "problem": "Wrong passphrase, or the file is damaged", "wrongPassphrase": true })
        );
    }
}
