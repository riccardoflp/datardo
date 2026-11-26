//! Ported from `src/features/backup/archive-write.ts`
//! Feature: backup.archive-write
//!
//! The bytes of an archive as `mongodump --archive --gzip` writes them, before gzip, so that `mongorestore` reads
//! Datardo's archives: the magic number, the prelude (a header, a document per collection, a terminator), then each
//! collection in turn, never alternating: its documents in a block, then its EOF header with the CRC-64 of its
//! documents. The main process streams the documents between these pieces and gzips the whole.
//! <https://github.com/mongodb/mongo-tools/tree/master/common/archive>

use super::types::ArchiveCollection;
use datardo_shared::js::json_text;
use datardo_shared::json::Json;

/// The first 4 bytes of an archive, little-endian.
pub const ARCHIVE_MAGIC: u32 = 0x8199_e26d;

/// What ends the prelude and each block of an archive.
pub const TERMINATOR: [u8; 4] = [0xff, 0xff, 0xff, 0xff];

/// What the archive's header says wrote it.
pub const TOOL_VERSION: &str = "Datardo";

/// The server's version written when `buildInfo` did not give one.
pub const UNKNOWN_SERVER_VERSION: &str = "0.0.0";

/// The bytes of several pieces, one after the other.
#[must_use]
pub fn join_bytes<P: AsRef<[u8]>>(pieces: &[P]) -> Vec<u8> {
    let mut joined = Vec::with_capacity(pieces.iter().map(|piece| piece.as_ref().len()).sum());
    for piece in pieces {
        joined.extend_from_slice(piece.as_ref());
    }
    joined
}

/// The ECMA polynomial, reflected, as Go's `hash/crc64` uses it (CRC-64/XZ).
const ECMA_REFLECTED: u64 = 0xc96c_5795_d787_0f42;

/// The table of CRC-64/XZ, one entry a byte.
const CRC_TABLE: [u64; 256] = {
    let mut table = [0_u64; 256];
    let mut byte = 0;
    while byte < 256 {
        let mut crc = byte as u64;
        let mut bit = 0;
        while bit < 8 {
            crc = if crc & 1 == 1 { (crc >> 1) ^ ECMA_REFLECTED } else { crc >> 1 };
            bit += 1;
        }
        table[byte] = crc;
        byte += 1;
    }
    table
};

/// The checksum of a collection's documents, updated as they come, as the archive's EOF header carries it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Crc64 {
    // Kept inverted between updates, as Go does.
    crc: u64,
}

impl Default for Crc64 {
    fn default() -> Self {
        Self::new()
    }
}

impl Crc64 {
    /// A checksum of no bytes yet.
    #[must_use]
    pub const fn new() -> Self {
        Self { crc: u64::MAX }
    }

    /// Adds the bytes of a document.
    pub fn update(&mut self, bytes: &[u8]) {
        let mut crc = self.crc;
        for byte in bytes {
            let index = usize::from(crc.to_le_bytes()[0] ^ byte);
            crc = (crc >> 8) ^ CRC_TABLE.get(index).copied().unwrap_or(0);
        }
        self.crc = crc;
    }

    /// The checksum, as the signed int64 of the archive: 0 for no bytes.
    #[must_use]
    pub const fn value(&self) -> i64 {
        i64::from_le_bytes((!self.crc).to_le_bytes())
    }
}

/// The checksum of documents given at once.
#[must_use]
pub fn checksum_of<D: AsRef<[u8]>>(documents: &[D]) -> i64 {
    let mut checksum = Crc64::new();
    for document in documents {
        checksum.update(document.as_ref());
    }
    checksum.value()
}

/// A value of a header document: a string, a boolean, an `Int32` (a number) or an `Int64` (a bigint).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum HeaderValue {
    /// A string.
    Text(String),
    /// A boolean.
    Bool(bool),
    /// An `Int32`.
    Int32(i32),
    /// An `Int64`.
    Int64(i64),
}

/// The length of a BSON piece as its `int32`; a piece longer than 2 GB is cut as `setInt32` cuts it.
fn int32_bytes(length: usize) -> [u8; 4] {
    #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
    let length = length as i32;
    length.to_le_bytes()
}

fn c_string(text: &str) -> Vec<u8> {
    join_bytes(&[text.as_bytes(), &[0]])
}

fn element(name: &str, value: &HeaderValue) -> Vec<u8> {
    match value {
        HeaderValue::Text(value) => {
            let text = value.as_bytes();
            join_bytes(&[&[0x02][..], &c_string(name), &int32_bytes(text.len() + 1), text, &[0]])
        }
        HeaderValue::Bool(value) => join_bytes(&[&[0x08][..], &c_string(name), &[u8::from(*value)]]),
        HeaderValue::Int64(value) => join_bytes(&[&[0x12][..], &c_string(name), &value.to_le_bytes()]),
        HeaderValue::Int32(value) => join_bytes(&[&[0x10][..], &c_string(name), &value.to_le_bytes()]),
    }
}

/// A BSON document of the fields given, in their order: the few types the headers of an archive hold.
#[must_use]
pub fn header_document(fields: &[(&str, HeaderValue)]) -> Vec<u8> {
    let pieces: Vec<Vec<u8>> = fields.iter().map(|(name, value)| element(name, value)).collect();
    let body = join_bytes(&pieces);
    join_bytes(&[&int32_bytes(body.len() + 5)[..], &body, &[0]])
}

/// The start of an archive, up to the end of its prelude: the magic number, the header `{ concurrent_collections: 1,
/// version: '0.1', server_version, tool_version: 'Datardo' }`, a document per collection `{ db, collection, metadata,
/// size: 0, type }` with the metadata as canonical Extended JSON text, and a terminator.
#[must_use]
pub fn archive_prelude(server_version: &str, collections: &[ArchiveCollection]) -> Vec<u8> {
    let server_version = if server_version.is_empty() { UNKNOWN_SERVER_VERSION } else { server_version };
    let header = header_document(&[
        ("concurrent_collections", HeaderValue::Int32(1)),
        ("version", HeaderValue::Text("0.1".to_owned())),
        ("server_version", HeaderValue::Text(server_version.to_owned())),
        ("tool_version", HeaderValue::Text(TOOL_VERSION.to_owned())),
    ]);
    let mut pieces = vec![ARCHIVE_MAGIC.to_le_bytes().to_vec(), header];
    pieces.extend(collections.iter().map(|each| {
        header_document(&[
            ("db", HeaderValue::Text(each.database.clone())),
            ("collection", HeaderValue::Text(each.collection.clone())),
            ("metadata", HeaderValue::Text(json_text(&Json::Object(each.metadata.clone())))),
            ("size", HeaderValue::Int32(0)),
            ("type", HeaderValue::Text(each.type_.clone())),
        ])
    }));
    pieces.push(TERMINATOR.to_vec());
    join_bytes(&pieces)
}

/// The header of a block of a collection's documents `{ db, collection, EOF: false, CRC: 0 }`; with a checksum, the
/// EOF header that ends the collection `{ db, collection, EOF: true, CRC: <checksum> }`.
#[must_use]
pub fn namespace_header(database: &str, collection: &str, checksum: Option<i64>) -> Vec<u8> {
    header_document(&[
        ("db", HeaderValue::Text(database.to_owned())),
        ("collection", HeaderValue::Text(collection.to_owned())),
        ("EOF", HeaderValue::Bool(checksum.is_some())),
        ("CRC", HeaderValue::Int64(checksum.unwrap_or(0))),
    ])
}

/// The bytes of one collection after the prelude: when it has documents, a block (its header, the documents as stored, a
/// terminator); then, for a view or an empty collection too, its EOF header and a terminator.
#[must_use]
pub fn collection_section<D: AsRef<[u8]>>(database: &str, collection: &str, documents: &[D]) -> Vec<Vec<u8>> {
    let mut pieces = Vec::with_capacity(documents.len() + 4);
    if !documents.is_empty() {
        pieces.push(namespace_header(database, collection, None));
        pieces.extend(documents.iter().map(|document| document.as_ref().to_vec()));
        pieces.push(TERMINATOR.to_vec());
    }
    pieces.push(namespace_header(database, collection, Some(checksum_of(documents))));
    pieces.push(TERMINATOR.to_vec());
    pieces
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::backup::archive_read::HeaderField;
    use crate::backup::archive_read::header_fields;
    use crate::backup::testing::{archive_fixture, entry, fixture_bytes, fixture_list, things_archive};

    mod backup_archive_write {
        use super::*;

        #[test]
        fn checks_the_9_bytes_123456789_as_0x995dc9bbdf1939fa_a_signed_int64() {
            #[allow(clippy::cast_possible_wrap)]
            let expected = 0x995d_c9bb_df19_39fa_u64 as i64;
            assert_eq!(checksum_of(&[b"123456789"]), expected);
            assert_eq!(archive_fixture()["checksums"]["digits"], expected.to_string());
            let things = fixture_list("things");
            assert_eq!(archive_fixture()["checksums"]["things"], checksum_of(&things).to_string());
        }

        #[test]
        fn checks_hello_then_archive_as_hello_archive_and_no_bytes_as_0() {
            let mut parts = Crc64::new();
            parts.update(b"hello, ");
            parts.update(b"archive");
            assert_eq!(parts.value(), checksum_of(&[b"hello, archive"]));
            assert_eq!(archive_fixture()["checksums"]["words"], parts.value().to_string());
            assert_eq!(checksum_of::<&[u8]>(&[]), 0);
        }

        #[test]
        fn writes_the_prelude_the_block_and_the_end_of_things_then_the_end_of_the_view_with_crc_0() {
            let prelude =
                archive_prelude("8.2.0", &[entry("shop", "things", "collection"), entry("shop", "recent", "view")]);
            assert_eq!(prelude.get(..4), Some(&0x8199_e26d_u32.to_le_bytes()[..]));
            let size = prelude.get(4..8).and_then(|bytes| <[u8; 4]>::try_from(bytes).ok()).map(i32::from_le_bytes);
            let size = usize::try_from(size.unwrap_or(0)).unwrap_or(0);
            let header = header_fields(&prelude[4..4 + size]).unwrap();
            assert_eq!(header.get("version"), Some(&HeaderField::Text("0.1".into())));
            assert_eq!(header.get("server_version"), Some(&HeaderField::Text("8.2.0".into())));
            assert_eq!(header.get("tool_version"), Some(&HeaderField::Text("Datardo".into())));
            assert_eq!(&prelude[prelude.len() - 4..], &TERMINATOR);
            let things = fixture_list("things");
            let mut pieces = collection_section("shop", "things", &things);
            pieces.extend(collection_section::<&[u8]>("shop", "recent", &[]));
            let kinds: Vec<&str> = pieces.iter().map(|piece| if piece.len() == 4 { "T" } else { "D" }).collect();
            assert_eq!(kinds, ["D", "D", "D", "D", "T", "D", "T", "D", "T"]);
            let end = namespace_header("shop", "recent", Some(0));
            let fields = header_fields(&end).unwrap();
            assert_eq!(
                fields.iter().map(|(name, value)| (name, value.clone())).collect::<Vec<_>>(),
                [
                    ("db", HeaderField::Text("shop".into())),
                    ("collection", HeaderField::Text("recent".into())),
                    ("EOF", HeaderField::Bool(true)),
                    ("CRC", HeaderField::Int64(0)),
                ]
            );
            // The bytes are those the TypeScript writes.
            assert_eq!(end, fixture_bytes("recentEnd"));
            assert_eq!(things_archive(), fixture_bytes("thingsArchive"));
            assert_eq!(
                archive_prelude("8.2.0", &[entry("shop", "things", "collection")]),
                fixture_bytes("thingsPrelude")
            );
        }

        #[test]
        fn gives_back_every_document_byte_for_byte_then_the_end_of_each_collection() {
            use crate::backup::testing::{items, said, source};
            let read = items(source(things_archive(), "shop.agz", None)).unwrap();
            assert_eq!(said(&read), ["things:1", "things:2", "things:3", "end things", "end recent"]);
            let documents: Vec<Vec<u8>> = read
                .iter()
                .filter_map(|item| match item {
                    crate::backup::types::ArchiveItem::Document { bytes, .. } => Some(bytes.0.clone()),
                    crate::backup::types::ArchiveItem::End { .. } => None,
                })
                .collect();
            assert_eq!(documents, fixture_list("things"));
        }

        #[test]
        fn keeps_an_int64_of_a_view_pipeline_an_int64_in_the_metadata_of_the_archive() {
            use crate::backup::archive_read::read_archive_collections;
            use crate::backup::folder_layout::collection_metadata;
            use crate::backup::testing::{collection_info, source};
            use serde_json::json;
            let options = json!({ "viewOn": "orders", "pipeline": [{ "$limit": { "$numberLong": "5" } }] });
            let view = ArchiveCollection {
                database: "shop".into(),
                collection: "recent".into(),
                type_: "view".into(),
                metadata: collection_metadata(&collection_info("recent", "view", Some(options), None), &[]),
            };
            let prelude = archive_prelude("8.2.0", &[view]);
            assert_eq!(prelude, fixture_bytes("viewPrelude"));
            let listed = read_archive_collections(source(prelude, "shop.agz", None)).unwrap();
            assert_eq!(
                listed.first().map(|each| Json::Object(each.metadata.clone())),
                Some(json!({
                    "options": { "viewOn": "orders", "pipeline": [{ "$limit": { "$numberLong": "5" } }] },
                    "indexes": [],
                    "collectionName": "recent",
                    "type": "view",
                }))
            );
            // Names beyond ASCII, a text of JSON with escapes, numbers as JavaScript writes them, no server version.
            let options = json!({ "size": 1.5, "max": 1e21, "note": "é\u{1}\u{2028}" });
            let index = json!({ "v": { "$numberInt": "2" }, "key": { "_id": { "$numberInt": "1" } }, "name": "_id_", "ns": "café.naïve" });
            let name = "naïve \"quoted\"\n";
            let info = collection_info(name, "collection", Some(options), Some("ab"));
            let unicode = ArchiveCollection {
                database: "café".into(),
                collection: name.into(),
                type_: "collection".into(),
                metadata: collection_metadata(&info, &[index.as_object().cloned().unwrap()]),
            };
            assert_eq!(archive_prelude("", &[unicode]), fixture_bytes("unicodePrelude"));
        }
    }
}
