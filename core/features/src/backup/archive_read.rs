//! Ported from `src/features/backup/archive-read.ts`
//! Feature: backup.archive-read
//!
//! Reads an archive, Datardo's or mongodump's, gzipped or not, in one pass: its list of collections, then each document
//! byte for byte with its collection, and the end of each collection once its checksum is checked. Gzip is recognized
//! from the first two bytes, never from the extension; the main process gives the bytes of the file as they are read
//! and the means to gunzip them, and nothing here touches the disk.
//!
//! The TypeScript read with async generators. Here the same reading is a parser the bytes are pushed into
//! ([`BsonFrames`], [`ArchiveParser`]), which a main process reading a file, in a thread or not, feeds as it reads; and
//! over it the TypeScript's functions, which pull the bytes from an iterator ([`read_archive`],
//! [`read_archive_collections`], [`bson_frames`]).

use super::archive_write::{ARCHIVE_MAGIC, Crc64};
use super::text::archive_text;
use super::types::{
    ArchiveCollection, ArchiveItem, BackupCollection, BackupDatabase, DEEPEST_METADATA, JsonDocument, LARGEST_DOCUMENT,
    nesting,
};
use crate::tree::types::compare_names;
use datardo_shared::feature::{Decided, Failure};
use datardo_shared::js::text_decode;
use datardo_shared::json::{Bytes, Json};
use datardo_shared::state::Record;
use datardo_shared::text_units::{group_thousands, js_number_text};
use std::collections::{HashMap, VecDeque};

/// Pieces of bytes as they are read, each a piece or why it could not be read.
pub type Chunks<'a> = Box<dyn Iterator<Item = Decided<Vec<u8>>> + 'a>;

/// What gunzips the bytes of a file: the pieces of the file in, the pieces gunzipped out.
pub type Gunzip<'a> = Box<dyn FnOnce(Chunks<'a>) -> Chunks<'a> + 'a>;

/// The bytes of a file as the main process reads them, with what gunzips them and what counts them.
pub struct ArchiveSource<'a> {
    /// The name of the file, for the messages.
    pub name: String,
    /// The bytes, as they are read.
    pub chunks: Chunks<'a>,
    /// What gunzips them.
    pub gunzip: Gunzip<'a>,
    /// Told the number of bytes of each piece read from the file, compressed, for the progress.
    pub on_bytes: Option<Box<dyn FnMut(usize) + 'a>>,
}

/// What [`BsonFrames`] reads: an archive, where `ff ff ff ff` is a terminator, or a `.bson` file.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FramesOf {
    /// An archive.
    Archive,
    /// A `.bson` file.
    Bson,
}

/// Whether a file is gzipped, from its first two bytes `1f 8b`.
#[must_use]
pub fn is_gzip(head: &[u8]) -> bool {
    head.first() == Some(&0x1f) && head.get(1) == Some(&0x8b)
}

/// What a `DataView` throws when it reads past the end of its bytes.
fn out_of_bounds() -> Failure {
    Failure::new("Offset is outside the bounds of the DataView")
}

/// The `N` bytes at `offset`, or the failure of a `DataView` that reads past the end.
fn bytes_at<const N: usize>(bytes: &[u8], offset: i64) -> Decided<[u8; N]> {
    let start = usize::try_from(offset).map_err(|_| out_of_bounds())?;
    bytes
        .get(start..start.saturating_add(N))
        .and_then(|piece| <[u8; N]>::try_from(piece).ok())
        .ok_or_else(out_of_bounds)
}

fn int32_at(bytes: &[u8], offset: i64) -> Decided<i32> {
    bytes_at::<4>(bytes, offset).map(i32::from_le_bytes)
}

/// A frame of BSON: a document's bytes, or `None` for a terminator of an archive.
pub type Frame = Option<Vec<u8>>;

/// The BSON documents of a stream of bytes, one piece of bytes each, whole even when split across reads; for an
/// archive, `None` for each terminator. A size below 5 bytes or above 48 MB is not BSON.
#[derive(Clone, Debug)]
pub struct BsonFrames {
    name: String,
    frames_of: FramesOf,
    pending: Vec<u8>,
    offset: usize,
}

impl BsonFrames {
    /// The frames of the file `name` (for the messages), none read yet.
    #[must_use]
    pub fn new(name: &str, frames_of: FramesOf) -> Self {
        Self { name: name.to_owned(), frames_of, pending: Vec::new(), offset: 0 }
    }

    /// Reads the next bytes: the frames they complete go to `out`, in order, before the failure of a size that is not
    /// BSON.
    ///
    /// # Errors
    /// `<file> is not a mongodump archive (invalid document at byte <n>).`, or `a BSON file`.
    pub fn push(&mut self, chunk: &[u8], out: &mut Vec<Frame>) -> Decided<()> {
        self.pending.extend_from_slice(chunk);
        let mut at = 0;
        let result = loop {
            let Some(rest) = self.pending.get(at..) else { break Ok(()) };
            let Ok(head) = bytes_at::<4>(rest, 0) else { break Ok(()) };
            let size = i32::from_le_bytes(head);
            if self.frames_of == FramesOf::Archive && size == -1 {
                out.push(None);
                at += 4;
                self.offset += 4;
                continue;
            }
            let Some(size) = usize::try_from(size).ok().filter(|size| (5..=LARGEST_DOCUMENT).contains(size)) else {
                #[allow(clippy::cast_precision_loss)]
                let byte = group_thousands(self.offset as f64);
                break Err(Failure::new(archive_text::invalid_document(
                    &self.name,
                    self.frames_of == FramesOf::Archive,
                    &byte,
                )));
            };
            let Some(frame) = rest.get(..size) else { break Ok(()) };
            out.push(Some(frame.to_vec()));
            at += size;
            self.offset += size;
        };
        self.pending.drain(..at.min(self.pending.len()));
        result
    }

    /// Ends the reading: the bytes left are a document cut short.
    ///
    /// # Errors
    /// `<file> is truncated: its last document is incomplete.`
    pub fn finish(&self) -> Decided<()> {
        if self.pending.is_empty() {
            Ok(())
        } else {
            Err(Failure::new(archive_text::last_document_incomplete(&self.name)))
        }
    }
}

/// The frames of pieces of bytes, as the iterator `bsonFrames` of the TypeScript gave them.
struct FramesReading<'a> {
    chunks: Chunks<'a>,
    frames: BsonFrames,
    queue: VecDeque<Decided<Frame>>,
    ended: bool,
}

impl Iterator for FramesReading<'_> {
    type Item = Decided<Frame>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some(frame) = self.queue.pop_front() {
                return Some(frame);
            }
            if self.ended {
                return None;
            }
            let mut out = Vec::new();
            let result = match self.chunks.next() {
                Some(Ok(chunk)) => self.frames.push(&chunk, &mut out),
                Some(Err(failure)) => Err(failure),
                None => {
                    self.ended = true;
                    self.frames.finish()
                }
            };
            self.queue.extend(out.into_iter().map(Ok));
            if let Err(failure) = result {
                self.queue.push_back(Err(failure));
                self.ended = true;
            }
        }
    }
}

/// The BSON documents of pieces of bytes as they are read ([`BsonFrames`]); the reading ends at its first failure.
pub fn bson_frames<'a>(
    chunks: Chunks<'a>,
    name: &str,
    frames_of: FramesOf,
) -> Box<dyn Iterator<Item = Decided<Frame>> + 'a> {
    Box::new(FramesReading { chunks, frames: BsonFrames::new(name, frames_of), queue: VecDeque::new(), ended: false })
}

/// The bytes of the file, gunzipped when its first two bytes say it is gzipped.
fn file_bytes(source: ArchiveSource<'_>) -> Chunks<'_> {
    let ArchiveSource { chunks, gunzip, mut on_bytes, .. } = source;
    let mut raw: Chunks<'_> = Box::new(chunks.inspect(move |chunk| {
        if let (Ok(chunk), Some(counted)) = (chunk, on_bytes.as_mut()) {
            counted(chunk.len());
        }
    }));
    let mut head = Vec::new();
    let mut failure = None;
    while head.len() < 2 {
        match raw.next() {
            None => break,
            Some(Ok(chunk)) => head.extend_from_slice(&chunk),
            Some(Err(error)) => {
                failure = Some(error);
                break;
            }
        }
    }
    let gzipped = is_gzip(&head);
    let first: Vec<Decided<Vec<u8>>> =
        [(!head.is_empty()).then_some(Ok(head)), failure.map(Err)].into_iter().flatten().collect();
    let all: Chunks<'_> = Box::new(first.into_iter().chain(raw));
    if gzipped { gunzip(all) } else { all }
}

/// A field of a header document, of the few types headers hold; [`HeaderField::Undefined`] for the others.
#[derive(Clone, PartialEq, Debug)]
pub enum HeaderField {
    /// A string.
    Text(String),
    /// A boolean.
    Bool(bool),
    /// A `Double` or an `Int32`, a number of JavaScript.
    Number(f64),
    /// An `Int64`, a bigint of JavaScript.
    Int64(i64),
    /// Another type: `undefined`.
    Undefined,
}

/// The fields of a header document, by name, in JavaScript's order.
pub type HeaderFields = Record<HeaderField>;

/// Where the C string that starts at `from` ends: its 0, or the end of the bytes.
fn c_string_end(bytes: &[u8], from: i64) -> i64 {
    let length = i64::try_from(bytes.len()).unwrap_or(i64::MAX);
    let Ok(start) = usize::try_from(from) else { return length };
    bytes
        .get(start..)
        .and_then(|rest| rest.iter().position(|byte| *byte == 0))
        .and_then(|found| i64::try_from(start + found).ok())
        .unwrap_or(length)
}

/// The bytes from `begin` to `end` as `subarray` gives them: a negative index from the end, both clamped.
fn subarray(bytes: &[u8], begin: i64, end: i64) -> &[u8] {
    let length = i64::try_from(bytes.len()).unwrap_or(i64::MAX);
    let clamp = |index: i64| if index < 0 { (length + index).max(0) } else { index.min(length) };
    let (begin, end) = (clamp(begin), clamp(end));
    let begin = usize::try_from(begin).unwrap_or(0);
    let end = usize::try_from(end).unwrap_or(0);
    bytes.get(begin..end.max(begin)).unwrap_or_default()
}

/// How many bytes the value of a BSON type takes, from where it starts.
fn value_size(bytes: &[u8], type_: u8, at: i64) -> Decided<i64> {
    Ok(match type_ {
        0x01 | 0x09 | 0x11 | 0x12 => 8,
        0x02 | 0x0d | 0x0e => 4 + i64::from(int32_at(bytes, at)?),
        0x03 | 0x04 | 0x0f => i64::from(int32_at(bytes, at)?),
        0x05 => 5 + i64::from(int32_at(bytes, at)?),
        0x07 => 12,
        0x08 => 1,
        0x0b => c_string_end(bytes, c_string_end(bytes, at) + 1) + 1 - at,
        0x0c => 4 + i64::from(int32_at(bytes, at)?) + 12,
        0x10 => 4,
        0x13 => 16,
        _ => 0,
    })
}

fn field_value(bytes: &[u8], type_: u8, at: i64) -> Decided<HeaderField> {
    Ok(match type_ {
        0x01 => HeaderField::Number(f64::from_le_bytes(bytes_at::<8>(bytes, at)?)),
        0x02 => {
            let end = at + 4 + i64::from(int32_at(bytes, at)?) - 1;
            HeaderField::Text(text_decode(subarray(bytes, at + 4, end)))
        }
        0x08 => HeaderField::Bool(usize::try_from(at).ok().and_then(|at| bytes.get(at)) == Some(&1)),
        0x10 => HeaderField::Number(f64::from(int32_at(bytes, at)?)),
        0x12 => HeaderField::Int64(i64::from_le_bytes(bytes_at::<8>(bytes, at)?)),
        _ => HeaderField::Undefined,
    })
}

/// The top-level fields of a header document of an archive: strings, booleans, numbers; others are skipped.
///
/// # Errors
/// What a `DataView` throws when a size in the document points past its end.
pub fn header_fields(bytes: &[u8]) -> Decided<HeaderFields> {
    let mut fields = HeaderFields::new();
    let length = i64::try_from(bytes.len()).unwrap_or(i64::MAX);
    let mut at: i64 = 4;
    while at < length - 1 {
        let type_ = usize::try_from(at).ok().and_then(|at| bytes.get(at)).copied().unwrap_or(0);
        let name_end = c_string_end(bytes, at + 1);
        let name = text_decode(subarray(bytes, at + 1, name_end));
        let start = name_end + 1;
        fields.insert(name, field_value(bytes, type_, start)?);
        let size = value_size(bytes, type_, start)?;
        if type_ == 0 || size <= 0 {
            break;
        }
        at = start + size;
    }
    Ok(fields)
}

fn text_field(fields: &HeaderFields, name: &str) -> String {
    match fields.get(name) {
        Some(HeaderField::Text(text)) => text.clone(),
        _ => String::new(),
    }
}

/// A collection of the list, its metadata read with limits (R14.4).
fn listed_collection(frame: &[u8], name: &str) -> Decided<ArchiveCollection> {
    let fields = header_fields(frame)?;
    let database = text_field(&fields, "db");
    let collection = text_field(&fields, "collection");
    let text = text_field(&fields, "metadata");
    let invalid = || Failure::new(archive_text::invalid_metadata(name, &format!("{database}.{collection}")));
    // Text that is not JSON threw the parser's SyntaxError in TypeScript; here it is metadata that can't be read.
    let parsed: Json = if text.is_empty() {
        Json::Object(JsonDocument::new())
    } else {
        serde_json::from_str(&text).map_err(|_| invalid())?
    };
    let metadata = match parsed {
        Json::Object(metadata) if nesting(&Json::Object(metadata.clone()), DEEPEST_METADATA) <= DEEPEST_METADATA => {
            metadata
        }
        _ => return Err(invalid()),
    };
    let type_ = text_field(&fields, "type");
    Ok(ArchiveCollection {
        database,
        collection,
        metadata,
        type_: if type_.is_empty() { "collection".to_owned() } else { type_ },
    })
}

/// What an archive gives as it is read: the list of collections first, then the documents and the ends.
#[derive(Clone, PartialEq, Debug)]
pub enum ArchiveEvent {
    /// The list of collections.
    Collections(Vec<ArchiveCollection>),
    /// A document, or the end of a collection.
    Item(ArchiveItem),
}

/// Where the reading of an archive is.
#[derive(Clone, Debug)]
enum Stage {
    /// Before the magic number: the bytes of it read so far.
    Magic(Vec<u8>),
    /// Before the header.
    Header,
    /// In the list of collections.
    List(Vec<ArchiveCollection>),
    /// After the list.
    Body,
}

/// The open block: the collection whose documents come until the next terminator.
#[derive(Clone, Debug)]
struct Block {
    database: String,
    collection: String,
    key: String,
}

/// The end of a collection, once the checksum of all its blocks is that of its EOF header.
fn ended(fields: &HeaderFields, checksum: Crc64, name: &str) -> Decided<ArchiveItem> {
    let database = text_field(fields, "db");
    let collection = text_field(fields, "collection");
    let matches = match fields.get("CRC") {
        Some(HeaderField::Int64(given)) => *given == checksum.value(),
        Some(HeaderField::Number(given)) => {
            if !given.is_finite() || given.fract() != 0.0 {
                return Err(Failure::new(format!(
                    "The number {} cannot be converted to a BigInt because it is not an integer",
                    js_number_text(*given)
                )));
            }
            // A whole number beyond the range of an Int64 is never the checksum, as `BigInt(number)` is not.
            #[allow(clippy::cast_possible_truncation)]
            let given = *given as i128;
            given == i128::from(checksum.value())
        }
        _ => true,
    };
    if !matches {
        return Err(Failure::new(archive_text::damaged(name, &format!("{database}.{collection}"))));
    }
    Ok(ArchiveItem::End { database, collection })
}

/// Reads an archive, after gunzip, as its bytes are pushed: the list of collections, then the documents and the ends
/// of the collections; checks each checksum.
#[derive(Clone, Debug)]
pub struct ArchiveParser {
    name: String,
    stage: Stage,
    frames: BsonFrames,
    checksums: HashMap<String, Crc64>,
    block: Option<Block>,
}

impl ArchiveParser {
    /// The reading of the archive `name` (for the messages), nothing read yet.
    #[must_use]
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            stage: Stage::Magic(Vec::new()),
            frames: BsonFrames::new(name, FramesOf::Archive),
            checksums: HashMap::new(),
            block: None,
        }
    }

    /// Reads the next bytes: what they complete goes to `out`, in order, before a failure.
    ///
    /// # Errors
    /// A file that is not an archive, a document that is not BSON, metadata that can't be read, a checksum that does
    /// not match: the messages of `archiveText`.
    pub fn push(&mut self, chunk: &[u8], out: &mut Vec<ArchiveEvent>) -> Decided<()> {
        let bytes = if let Stage::Magic(start) = &mut self.stage {
            start.extend_from_slice(chunk);
            let Ok(magic) = bytes_at::<4>(start, 0) else { return Ok(()) };
            if u32::from_le_bytes(magic) != ARCHIVE_MAGIC {
                return Err(Failure::new(archive_text::not_an_archive(&self.name)));
            }
            let rest = start.get(4..).unwrap_or_default().to_vec();
            self.stage = Stage::Header;
            rest
        } else {
            chunk.to_vec()
        };
        let mut frames = Vec::new();
        let result = self.frames.push(&bytes, &mut frames);
        for frame in frames {
            self.frame(frame, out)?;
        }
        result
    }

    /// Ends the reading: an archive cut short says where.
    ///
    /// # Errors
    /// `<file> is not a mongodump archive …`, `… its last document is incomplete.`, `… it ends in its list of
    /// collections.`, `… <namespace> is incomplete.`
    pub fn finish(&self) -> Decided<()> {
        if matches!(self.stage, Stage::Magic(_)) {
            return Err(Failure::new(archive_text::not_an_archive(&self.name)));
        }
        self.frames.finish()?;
        match &self.stage {
            Stage::Magic(_) | Stage::Header => Err(Failure::new(archive_text::not_an_archive(&self.name))),
            Stage::List(_) => Err(Failure::new(archive_text::ends_in_list(&self.name))),
            Stage::Body => match &self.block {
                Some(block) => Err(Failure::new(archive_text::incomplete(
                    &self.name,
                    &format!("{}.{}", block.database, block.collection),
                ))),
                None => Ok(()),
            },
        }
    }

    fn frame(&mut self, frame: Frame, out: &mut Vec<ArchiveEvent>) -> Decided<()> {
        match &mut self.stage {
            Stage::Magic(_) | Stage::Header => {
                if frame.is_none() {
                    return Err(Failure::new(archive_text::not_an_archive(&self.name)));
                }
                self.stage = Stage::List(Vec::new());
            }
            Stage::List(collections) => match frame {
                Some(frame) => collections.push(listed_collection(&frame, &self.name)?),
                None => {
                    out.push(ArchiveEvent::Collections(std::mem::take(collections)));
                    self.stage = Stage::Body;
                }
            },
            Stage::Body => match (frame, &self.block) {
                (None, _) => self.block = None,
                (Some(frame), Some(block)) => {
                    self.checksums.entry(block.key.clone()).or_default().update(&frame);
                    out.push(ArchiveEvent::Item(ArchiveItem::Document {
                        database: block.database.clone(),
                        collection: block.collection.clone(),
                        bytes: Bytes(frame),
                    }));
                }
                (Some(frame), None) => {
                    let fields = header_fields(&frame)?;
                    let database = text_field(&fields, "db");
                    let collection = text_field(&fields, "collection");
                    let key = format!("{database}.{collection}");
                    let checksum = *self.checksums.entry(key.clone()).or_default();
                    if fields.get("EOF") == Some(&HeaderField::Bool(true)) {
                        out.push(ArchiveEvent::Item(ended(&fields, checksum, &self.name)?));
                    } else {
                        self.block = Some(Block { database, collection, key });
                    }
                }
            },
        }
        Ok(())
    }
}

/// The reading of an archive from its source, event by event; it ends at its first failure.
struct ArchiveReading<'a> {
    bytes: Chunks<'a>,
    parser: ArchiveParser,
    queue: VecDeque<Decided<ArchiveEvent>>,
    ended: bool,
}

impl Iterator for ArchiveReading<'_> {
    type Item = Decided<ArchiveEvent>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some(event) = self.queue.pop_front() {
                return Some(event);
            }
            if self.ended {
                return None;
            }
            let mut out = Vec::new();
            let result = match self.bytes.next() {
                Some(Ok(chunk)) => self.parser.push(&chunk, &mut out),
                Some(Err(failure)) => Err(failure),
                None => {
                    self.ended = true;
                    self.parser.finish()
                }
            };
            self.queue.extend(out.into_iter().map(Ok));
            if let Err(failure) = result {
                self.queue.push_back(Err(failure));
                self.ended = true;
            }
        }
    }
}

/// The list of collections, then the documents and the ends of the collections; checks each checksum.
fn parse_archive(source: ArchiveSource<'_>) -> ArchiveReading<'_> {
    let parser = ArchiveParser::new(&source.name);
    ArchiveReading { bytes: file_bytes(source), parser, queue: VecDeque::new(), ended: false }
}

/// The collections of an archive, from its list: the rest of the file is not read.
///
/// # Errors
/// What [`ArchiveParser`] fails with before the end of the list.
pub fn read_archive_collections(source: ArchiveSource<'_>) -> Decided<Vec<ArchiveCollection>> {
    match parse_archive(source).next() {
        Some(Ok(ArchiveEvent::Collections(collections))) => Ok(collections),
        Some(Err(failure)) => Err(failure),
        Some(Ok(ArchiveEvent::Item(_))) | None => Ok(Vec::new()),
    }
}

/// The documents of an archive as they are read, and the end of each collection, its checksum checked; the reading
/// ends at its first failure.
pub fn read_archive(source: ArchiveSource<'_>) -> impl Iterator<Item = Decided<ArchiveItem>> + '_ {
    parse_archive(source).filter_map(|event| match event {
        Ok(ArchiveEvent::Item(item)) => Some(Ok(item)),
        Ok(ArchiveEvent::Collections(_)) => None,
        Err(failure) => Some(Err(failure)),
    })
}

/// The databases of an archive for a restore: entries without a database (mongodump's `--oplog`) and `system.*`
/// collections left out, databases and collections sorted by name.
#[must_use]
pub fn archive_databases(collections: &[ArchiveCollection]) -> Vec<BackupDatabase> {
    let mut found: Vec<(String, Vec<(String, JsonDocument)>)> = Vec::new();
    for each in collections {
        if !each.database.is_empty() && !each.collection.starts_with("system.") {
            let mut meta = each.metadata.clone();
            meta.insert("type".to_owned(), Json::String(each.type_.clone()));
            let listed = (each.collection.clone(), meta);
            match found.iter_mut().find(|(name, _)| *name == each.database) {
                Some((_, list)) => list.push(listed),
                None => found.push((each.database.clone(), vec![listed])),
            }
        }
    }
    let mut databases: Vec<BackupDatabase> = found
        .into_iter()
        .map(|(name, mut list)| {
            list.sort_by(|one, other| compare_names(&one.0, &other.0));
            let collections = list
                .into_iter()
                .map(|(name, meta)| BackupCollection { name, bson: None, metadata: None, meta: Some(meta), size: 0.0 })
                .collect();
            BackupDatabase { name, folder: None, collections }
        })
        .collect();
    databases.sort_by(|one, other| compare_names(&one.name, &other.name));
    databases
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::backup::archive_write::{
        TERMINATOR, archive_prelude, checksum_of, collection_section, join_bytes, namespace_header,
    };
    use crate::backup::testing::{entry, fixture_bytes, fixture_list, in_pieces, items, said, source, things_archive};

    mod backup_archive_read {
        use super::*;

        #[test]
        fn reads_alternating_blocks_and_checks_a_over_all_its_blocks() {
            let documents = fixture_list("alternatingDocuments");
            let [x1, x2, y, z] = [&documents[0], &documents[1], &documents[2], &documents[3]];
            let archive = join_bytes(&[
                archive_prelude("8.2.0", &[entry("d", "a", "collection"), entry("d", "b", "collection")]),
                namespace_header("d", "a", None),
                x1.clone(),
                x2.clone(),
                TERMINATOR.to_vec(),
                namespace_header("d", "b", None),
                y.clone(),
                TERMINATOR.to_vec(),
                namespace_header("d", "a", None),
                z.clone(),
                TERMINATOR.to_vec(),
                namespace_header("d", "b", Some(checksum_of(&[y]))),
                TERMINATOR.to_vec(),
                namespace_header("d", "a", Some(checksum_of(&[x1, x2, z]))),
                TERMINATOR.to_vec(),
            ]);
            assert_eq!(archive, fixture_bytes("alternating"));
            let read = items(source(archive, "shop.agz", None)).unwrap();
            assert_eq!(said(&read), ["a:x1", "a:x2", "b:y", "a:z", "end b", "end a"]);
        }

        #[test]
        fn reads_things_events_2024_and_an_empty_collection_in_their_order() {
            let things = fixture_list("things");
            let nine = fixture_bytes("nine");
            let mut pieces = vec![archive_prelude(
                "8.2.0",
                &[
                    entry("shop", "things", "collection"),
                    entry("logs", "events.2024", "collection"),
                    entry("shop", "empty", "collection"),
                ],
            )];
            pieces.extend(collection_section("shop", "things", &things));
            pieces.extend(collection_section("logs", "events.2024", &[nine]));
            pieces.extend(collection_section::<&[u8]>("shop", "empty", &[]));
            let archive = join_bytes(&pieces);
            assert_eq!(archive, fixture_bytes("threeCollections"));
            let read = items(source(archive, "shop.agz", None)).unwrap();
            assert_eq!(
                said(&read),
                ["things:1", "things:2", "things:3", "end things", "events.2024:9", "end events.2024", "end empty"]
            );
        }

        #[test]
        fn refuses_a_plain_bson_file_or_one_gzipped_given_as_an_archive() {
            let bson = join_bytes(&fixture_list("things"));
            let message = "things.agz is not a mongodump archive (mongodump --archive, with or without --gzip).";
            assert_eq!(items(source(bson, "things.agz", None)).unwrap_err().message, message);
            let gzipped = fixture_bytes("thingsBsonGzip");
            assert_eq!(items(source(gzipped, "things.agz", None)).unwrap_err().message, message);
        }

        #[test]
        fn says_an_archive_cut_in_a_document_or_in_its_list_is_truncated() {
            let archive = things_archive();
            let prelude = archive_prelude("8.2.0", &[entry("shop", "things", "collection")]);
            let cut = archive[..prelude.len() + 60 + 6].to_vec();
            assert_eq!(
                items(source(cut, "shop.agz", None)).unwrap_err().message,
                "shop.agz is truncated: its last document is incomplete."
            );
            let list_only = prelude[..prelude.len() - 4].to_vec();
            assert_eq!(
                items(source(list_only, "shop.agz", None)).unwrap_err().message,
                "shop.agz is truncated: it ends in its list of collections."
            );
        }

        #[test]
        fn gives_a_document_split_across_two_reads_whole() {
            let read = items(source(things_archive(), "shop.agz", Some(7))).unwrap();
            assert_eq!(said(&read), ["things:1", "things:2", "things:3", "end things", "end recent"]);
        }

        #[test]
        fn reads_a_gzipped_archive_named_archive_and_a_plain_one_named_agz() {
            let gzipped = fixture_bytes("thingsArchiveGzip");
            assert_eq!(items(source(gzipped, "shop.archive", None)).unwrap().len(), 5);
            assert_eq!(items(source(things_archive(), "shop.agz", None)).unwrap().len(), 5);
        }

        #[test]
        fn says_a_changed_byte_of_a_document_of_shop_things_at_the_end_of_that_collection() {
            let changed = fixture_list("things");
            let documents: Vec<Vec<u8>> = changed
                .iter()
                .enumerate()
                .map(|(index, bytes)| {
                    let mut bytes = bytes.clone();
                    if index == 1 {
                        bytes[10] += 1;
                    }
                    bytes
                })
                .collect();
            let mut pieces = vec![
                archive_prelude("8.2.0", &[entry("shop", "things", "collection")]),
                namespace_header("shop", "things", None),
            ];
            pieces.extend(documents);
            pieces.push(TERMINATOR.to_vec());
            pieces.push(namespace_header("shop", "things", Some(checksum_of(&changed))));
            pieces.push(TERMINATOR.to_vec());
            let archive = join_bytes(&pieces);
            assert_eq!(archive, fixture_bytes("changed"));
            assert_eq!(
                items(source(archive, "shop.agz", None)).unwrap_err().message,
                "shop.agz is damaged: the checksum of shop.things doesn't match its documents."
            );
        }

        #[test]
        fn leaves_out_entries_without_a_database_and_system_collections_sorted_by_name() {
            let databases = archive_databases(&[
                entry("shop", "orders", "collection"),
                entry("", "oplog.rs", "collection"),
                entry("shop", "system.views", "collection"),
                entry("crm", "leads", "collection"),
                entry("shop", "carts", "collection"),
            ]);
            let names: Vec<(&str, Vec<&str>)> = databases
                .iter()
                .map(|each| {
                    (each.name.as_str(), each.collections.iter().map(|collection| collection.name.as_str()).collect())
                })
                .collect();
            assert_eq!(names, [("crm", vec!["leads"]), ("shop", vec!["carts", "orders"])]);
        }

        #[test]
        fn reads_the_documents_of_a_bson_file_one_by_one() {
            let frames: Vec<Frame> =
                bson_frames(in_pieces(join_bytes(&fixture_list("things")), 5), "things.bson", FramesOf::Bson)
                    .collect::<Decided<_>>()
                    .unwrap();
            let ids: Vec<Option<HeaderField>> = frames
                .iter()
                .map(|frame| frame.as_ref().and_then(|frame| header_fields(frame).ok()?.get("_id").cloned()))
                .collect();
            assert_eq!(
                ids,
                [Some(HeaderField::Number(1.0)), Some(HeaderField::Number(2.0)), Some(HeaderField::Number(3.0))]
            );
        }
    }
}
