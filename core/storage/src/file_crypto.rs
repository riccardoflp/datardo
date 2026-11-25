//! The primitives of `connection.encryption`: PBKDF2-SHA512, AES-256-GCM with a 16-byte IV and a 16-byte tag, and
//! random bytes. The format of the files is the feature's; this module only gives it the system's cryptography.
//!
//! Ported from `src/main/file-crypto.ts`.

use aes::Aes256;
use aes_gcm::AesGcm;
use aes_gcm::aead::array::Array;
use aes_gcm::aead::consts::U16;
use aes_gcm::aead::{Aead as _, KeyInit as _};
use sha2::Sha512;
use std::io;

/// AES-256-GCM with a 16-byte IV, as Node's `createCipheriv('aes-256-gcm', key, iv)` with an IV of 16 bytes.
type Aes256Gcm16 = AesGcm<Aes256, U16>;

/// The size of the tag.
pub const TAG_SIZE: usize = 16;

/// What sealing gives: the ciphertext and its tag.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Sealed {
    /// The ciphertext, as long as the plaintext.
    pub ciphertext: Vec<u8>,
    /// The tag.
    pub tag: Vec<u8>,
}

/// PBKDF2 with SHA-512 of the passphrase and the salt, `length` bytes.
#[must_use]
pub fn pbkdf2(passphrase: &[u8], salt: &[u8], iterations: u32, length: usize) -> Vec<u8> {
    let mut key = vec![0; length];
    pbkdf2::pbkdf2_hmac::<Sha512>(passphrase, salt, iterations, &mut key);
    key
}

fn cipher(key: &[u8], iv: &[u8]) -> Option<(Aes256Gcm16, Array<u8, U16>)> {
    let cipher = Aes256Gcm16::new_from_slice(key).ok()?;
    let nonce = Array::try_from(iv).ok()?;
    Some((cipher, nonce))
}

/// AES-256-GCM with a 16-byte tag.
///
/// # Errors
/// When the key is not 32 bytes or the IV not 16.
pub fn seal(key: &[u8], iv: &[u8], plaintext: &[u8]) -> io::Result<Sealed> {
    let invalid = || io::Error::new(io::ErrorKind::InvalidInput, "The key must be 32 bytes and the IV 16.");
    let (cipher, nonce) = cipher(key, iv).ok_or_else(invalid)?;
    let mut sealed = cipher.encrypt(&nonce, plaintext).map_err(|_| invalid())?;
    let tag = sealed.split_off(sealed.len().saturating_sub(TAG_SIZE));
    Ok(Sealed { ciphertext: sealed, tag })
}

/// The plaintext, or `None` when the tag does not match: a wrong passphrase or damaged data, which the feature says.
#[must_use]
pub fn open(key: &[u8], iv: &[u8], tag: &[u8], ciphertext: &[u8]) -> Option<Vec<u8>> {
    let (cipher, nonce) = cipher(key, iv)?;
    if tag.len() != TAG_SIZE {
        return None;
    }
    let joined = [ciphertext, tag].concat();
    cipher.decrypt(&nonce, joined.as_slice()).ok()
}

/// Random bytes from the system: the salt and the IVs.
///
/// # Errors
/// When the system gives none.
pub fn random(size: usize) -> io::Result<Vec<u8>> {
    let mut bytes = vec![0; size];
    getrandom::fill(&mut bytes).map_err(|error| io::Error::other(error.to_string()))?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    //! Vectors made with Node's `crypto`, which the Electron application used.

    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    #[test]
    fn derives_the_key_as_node_does() {
        let key = pbkdf2(b"passphrase", b"0123456789abcdef", 1000, 32);
        assert_eq!(hex(&key), "d689ab73b0a59364b0bf219ac9748c4f7391e3cb8e3282698a812191bcdd6186");
    }

    #[test]
    fn seals_and_opens_as_node_does_and_a_wrong_tag_opens_nothing() {
        let (key, iv) = ([7_u8; 32], [9_u8; 16]);
        let sealed = seal(&key, &iv, b"hello, file").unwrap();
        assert_eq!(hex(&sealed.ciphertext), "aaefe159005a14113e542c");
        assert_eq!(hex(&sealed.tag), "7f695fe05d7320b4a652cb3d7cb180f8");
        assert_eq!(open(&key, &iv, &sealed.tag, &sealed.ciphertext).as_deref(), Some(&b"hello, file"[..]));
        assert_eq!(open(&key, &iv, &[0; 16], &sealed.ciphertext), None);
        assert!(seal(&key[..16], &iv, b"x").is_err());
    }

    #[test]
    fn gives_random_bytes() {
        let (one, other) = (random(16).unwrap(), random(16).unwrap());
        assert_eq!(one.len(), 16);
        assert_ne!(one, other);
    }
}
