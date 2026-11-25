//! Ported from `src/features/gridfs/hex-dump.ts`
//! Feature: gridfs.hex-dump — the hex dump of the first bytes of a binary file: one line for every 16 bytes, its
//! offset in 8 hexadecimal digits, the bytes in two lower-case digits padded to 47 characters, and the bytes as
//! characters, those from 32 to 126 as they are and every other as `.`. Ported from Mongoster's `hexDump`.

/// Bytes on one line.
pub const BYTES_PER_LINE: usize = 16;

/// The width of the bytes of a line: 16 bytes of two digits and 15 spaces.
const HEX_WIDTH: usize = BYTES_PER_LINE * 3 - 1;

fn shown_character(byte: u8) -> char {
    if (32..=126).contains(&byte) { char::from(byte) } else { '.' }
}

/// Feature: gridfs.hex-dump — the lines of the bytes, joined by a line break; empty for no bytes.
#[must_use]
pub fn hex_dump(bytes: &[u8]) -> String {
    bytes
        .chunks(BYTES_PER_LINE)
        .enumerate()
        .map(|(index, line)| {
            let hex = line.iter().map(|byte| format!("{byte:02x}")).collect::<Vec<_>>().join(" ");
            let shown: String = line.iter().copied().map(shown_character).collect();
            format!("{:08x}  {hex:<HEX_WIDTH$}  {shown}", index * BYTES_PER_LINE)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    mod gridfs_hex_dump {
        use super::super::*;

        #[test]
        fn writes_the_16_bytes_of_a_png_header_on_one_line() {
            let bytes = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d, 0x49, 0x48, 0x44, 0x52];
            assert_eq!(hex_dump(&bytes), "00000000  89 50 4e 47 0d 0a 1a 0a 00 00 00 0d 49 48 44 52  .PNG........IHDR");
        }

        #[test]
        fn pads_the_bytes_of_hi_to_47_characters() {
            assert_eq!(hex_dump(b"Hi!"), format!("00000000  48 69 21{}  Hi!", " ".repeat(39)));
        }

        #[test]
        fn writes_20_bytes_on_two_lines_and_512_bytes_on_32_the_last_at_000001f0() {
            let twenty = hex_dump(&[0; 20]);
            let twenty: Vec<&str> = twenty.split('\n').collect();
            assert_eq!(twenty.len(), 2);
            assert!(twenty.get(1).is_some_and(|line| line.starts_with("00000010")));
            let lines = hex_dump(&[0; 512]);
            let lines: Vec<&str> = lines.split('\n').collect();
            assert_eq!(lines.len(), 32);
            assert!(lines.get(31).is_some_and(|line| line.starts_with("000001f0")));
            assert_eq!(hex_dump(&[]), "");
        }

        #[test]
        fn shows_31_32_126_and_127_as_a_space_and() {
            assert!(hex_dump(&[31, 32, 126, 127]).ends_with("  . ~."));
        }
    }
}
