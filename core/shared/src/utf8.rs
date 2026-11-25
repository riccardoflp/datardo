//! Bytes read as strict UTF-8 (RFC 3629): whole characters, and the bytes that start none. Ported from
//! `src/shared/utf8.ts`.

use serde::{Deserialize, Serialize};

/// One unit of bytes read as UTF-8: a whole character, or a byte that starts none.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", rename_all_fields = "camelCase")]
pub enum ByteUnit {
    /// A whole character.
    Character {
        /// Its code point.
        code_point: u32,
        /// The index of its first byte.
        start: usize,
        /// How many bytes it takes.
        length: usize,
    },
    /// A byte that starts no character.
    Byte {
        /// The byte.
        byte: u8,
        /// Its index.
        start: usize,
    },
}

/// The first bytes of a character of 2, 3 or 4 bytes, its length, and the range of the byte after it (RFC 3629,
/// table 3-7).
const LEADS: [(u8, u8, usize, u8, u8); 8] = [
    (0xc2, 0xdf, 2, 0x80, 0xbf),
    (0xe0, 0xe0, 3, 0xa0, 0xbf),
    (0xe1, 0xec, 3, 0x80, 0xbf),
    (0xed, 0xed, 3, 0x80, 0x9f),
    (0xee, 0xef, 3, 0x80, 0xbf),
    (0xf0, 0xf0, 4, 0x90, 0xbf),
    (0xf1, 0xf3, 4, 0x80, 0xbf),
    (0xf4, 0xf4, 4, 0x80, 0x8f),
];

/// The length of the strictly valid UTF-8 character at `index`, or 0: no overlong form, surrogate or code above
/// U+10FFFF.
#[must_use]
pub fn character_length(bytes: &[u8], index: usize) -> usize {
    let Some(&first) = bytes.get(index) else {
        return 0;
    };
    if first < 0x80 {
        return 1;
    }
    let lead = LEADS.iter().find(|(lead_low, lead_high, ..)| (*lead_low..=*lead_high).contains(&first));
    let Some(&(_, _, length, low, high)) = lead else {
        return 0;
    };
    if index + length > bytes.len() {
        return 0;
    }
    let second = bytes.get(index + 1).copied().unwrap_or(0);
    if second < low || second > high {
        return 0;
    }
    let continued = (2..length).all(|next| bytes.get(index + next).copied().unwrap_or(0) & 0xc0 == 0x80);
    if continued { length } else { 0 }
}

fn code_point_at(bytes: &[u8], index: usize, length: usize) -> u32 {
    let first = u32::from(bytes.get(index).copied().unwrap_or(0));
    if length == 1 {
        return first;
    }
    let mut value = first & (0x7f >> length);
    for next in 1..length {
        value = (value << 6) | (u32::from(bytes.get(index + next).copied().unwrap_or(0)) & 0x3f);
    }
    value
}

/// The bytes as characters of UTF-8, and the bytes that start none.
#[must_use]
pub fn byte_units(bytes: &[u8]) -> Vec<ByteUnit> {
    let mut units = Vec::new();
    let mut index = 0;
    while let Some(&byte) = bytes.get(index) {
        let length = character_length(bytes, index);
        if length == 0 {
            units.push(ByteUnit::Byte { byte, start: index });
            index += 1;
        } else {
            units.push(ByteUnit::Character { code_point: code_point_at(bytes, index, length), start: index, length });
            index += length;
        }
    }
    units
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::to_json;
    use serde_json::json;

    #[test]
    fn reads_whole_characters_and_the_bytes_that_start_none() {
        let bytes = [b'a', 0xc3, 0xa9, 0xff, 0xf0, 0x9f, 0x98, 0x80, 0xe2, 0x82];
        assert_eq!(
            to_json(&byte_units(&bytes)),
            json!([
                { "kind": "character", "codePoint": 97, "start": 0, "length": 1 },
                { "kind": "character", "codePoint": 233, "start": 1, "length": 2 },
                { "kind": "byte", "byte": 255, "start": 3 },
                { "kind": "character", "codePoint": 0x1f600, "start": 4, "length": 4 },
                { "kind": "byte", "byte": 0xe2, "start": 8 },
                { "kind": "byte", "byte": 0x82, "start": 9 }
            ])
        );
    }

    #[test]
    fn refuses_overlong_forms_surrogates_and_codes_above_the_last() {
        assert_eq!(character_length(&[0xc0, 0x80], 0), 0);
        assert_eq!(character_length(&[0xe0, 0x80, 0x80], 0), 0);
        assert_eq!(character_length(&[0xed, 0xa0, 0x80], 0), 0);
        assert_eq!(character_length(&[0xf4, 0x90, 0x80, 0x80], 0), 0);
        assert_eq!(character_length(&[0xe2, 0x82, 0xac], 0), 3);
        assert_eq!(character_length(&[0xe2, 0x82, 0x41], 0), 0);
        assert_eq!(character_length(&[], 0), 0);
    }
}
