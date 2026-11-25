//! A secret held in memory: a connection string, the options of a connection, the MCP token, a key. It is never
//! printed (its `Debug` writes `***`), never serialized, and its bytes are wiped when it is dropped (security.md,
//! "Secrets"; AGENTS.md: secrets are never logged).

use std::fmt;
use zeroize::{Zeroize as _, Zeroizing};

/// A secret text. Read it with [`Secret::expose`] where it is used, and nowhere else.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(Zeroizing<String>);

impl Secret {
    /// Keeps a text as a secret.
    #[must_use]
    pub fn new(text: String) -> Self {
        Self(Zeroizing::new(text))
    }

    /// The secret text, for the one place that needs it.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// A secret from bytes that must be UTF-8; the bytes are wiped either way.
    #[must_use]
    pub fn from_utf8(mut bytes: Vec<u8>) -> Option<Self> {
        match String::from_utf8(std::mem::take(&mut bytes)) {
            Ok(text) => Some(Self::new(text)),
            Err(error) => {
                error.into_bytes().zeroize();
                None
            }
        }
    }
}

impl From<&str> for Secret {
    fn from(text: &str) -> Self {
        Self::new(text.to_owned())
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(***)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_never_printed() {
        let secret = Secret::from("mongodb://ada:s3cret@db1");
        assert_eq!(format!("{secret:?}"), "Secret(***)");
        assert_eq!(secret.expose(), "mongodb://ada:s3cret@db1");
        assert!(Secret::from_utf8(vec![0xff]).is_none());
    }
}
