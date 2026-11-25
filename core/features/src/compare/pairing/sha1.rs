//! Ported from `src/features/compare/pairing/sha1.ts`
//! SHA-1 (FIPS 180-4) of a text's UTF-8 bytes, written out because the features use no dependency for it.
//! `compare.read` keeps one per document of the left side instead of the document (`compare.equality`), so that two
//! collections of 1,000,000 documents are compared with memory proportional to their number (QA11).

const INITIAL: [u32; 5] = [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476, 0xc3d2_e1f0];

/// The bytes with the padding of the algorithm: a 1 bit, zeros, and the length in bits on 64 bits.
fn padded(bytes: &[u8]) -> Vec<u8> {
    let length = (bytes.len() + 9).div_ceil(64) * 64;
    let mut out = Vec::with_capacity(length);
    out.extend_from_slice(bytes);
    out.push(0x80);
    out.resize(length - 8, 0);
    let bits = (bytes.len() as u64).wrapping_mul(8);
    out.extend_from_slice(&bits.to_be_bytes());
    out
}

fn round_value(round: usize, b: u32, c: u32, d: u32) -> u32 {
    if round < 20 {
        ((b & c) | (!b & d)).wrapping_add(0x5a82_7999)
    } else if round < 40 {
        (b ^ c ^ d).wrapping_add(0x6ed9_eba1)
    } else if round < 60 {
        ((b & c) | (b & d) | (c & d)).wrapping_add(0x8f1b_bcdc)
    } else {
        (b ^ c ^ d).wrapping_add(0xca62_c1d6)
    }
}

/// Mixes one block of 64 bytes into the state.
fn mix_block(state: &mut [u32; 5], block: &[u8; 64]) {
    let mut words = [0u32; 80];
    for (word, bytes) in words.iter_mut().zip(block.as_chunks::<4>().0) {
        *word = u32::from_be_bytes(*bytes);
    }
    for index in 16..80 {
        words[index] = (words[index - 3] ^ words[index - 8] ^ words[index - 14] ^ words[index - 16]).rotate_left(1);
    }
    let [mut a, mut b, mut c, mut d, mut e] = *state;
    for (round, word) in words.iter().enumerate() {
        let next = a.rotate_left(5).wrapping_add(round_value(round, b, c, d)).wrapping_add(e).wrapping_add(*word);
        e = d;
        d = c;
        c = b.rotate_left(30);
        b = a;
        a = next;
    }
    for (kept, value) in state.iter_mut().zip([a, b, c, d, e]) {
        *kept = kept.wrapping_add(value);
    }
}

/// The SHA-1 of the bytes, as 40 hexadecimal digits in lower case.
#[must_use]
pub fn sha1_bytes(bytes: &[u8]) -> String {
    let mut state = INITIAL;
    for block in padded(bytes).as_chunks::<64>().0 {
        mix_block(&mut state, block);
    }
    state.iter().map(|value| format!("{value:08x}")).collect()
}

/// The SHA-1 of the text's UTF-8 bytes, as 40 hexadecimal digits in lower case.
#[must_use]
pub fn sha1(text: &str) -> String {
    sha1_bytes(text.as_bytes())
}

#[cfg(test)]
mod tests {
    mod compare_read {
        use super::super::*;

        #[test]
        fn hashes_with_sha_1_as_fips_180_4_says() {
            assert_eq!(sha1(""), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
            assert_eq!(sha1("abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
            assert_eq!(
                sha1("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
                "84983e441c3bd26ebaae4aa1f95129e5e54670f1"
            );
            // What Node's `createHash('sha1')` gives for the same texts.
            let expected = [
                ("é ü 漢字 🎉".to_owned(), "2e4cb709c6ae889522fe2b745df6b98f74229883"),
                ("a".repeat(55), "c1c8bbdc22796e28c0e15163d20899b65621d65a"),
                ("a".repeat(56), "c2db330f6083854c99d4b5bfb6e8f29f201be699"),
                ("a".repeat(64), "0098ba824b5c16427bd7a1122a5a442a25ec644d"),
                ("x".repeat(10_000), "f8c5cde791c5056cf515881e701c8a9ecb439a75"),
            ];
            for (text, hash) in expected {
                assert_eq!(sha1(&text), hash);
            }
        }
    }
}
