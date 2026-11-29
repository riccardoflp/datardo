//! Ported from `src/features/gridfs/preview.ts`
//! Feature: gridfs.preview
//!
//! Reads as much of a file as a preview needs, and decides whether it is an image, a text or binary. It is read in two
//! rounds: first `db.fs.files.findOne({ _id: … })`, the files document as it is now, then, started again with that
//! document as `args.file`, `db.fs.chunks.find({ files_id: … }).sort({ n: 1 })` limited to the chunks that hold the
//! bytes wanted: all of them for an image, those of the first 262,144 bytes otherwise. Nothing is read of a file of 0
//! bytes, nor of an image of more than 4,194,304 bytes; the first round then gives the preview at once. Started with
//! `{ connection, database, bucket, id, file }`. Ported from Mongoster's `preview`, `trimUtf8`, `IMAGE_TYPES` and
//! `isTextType`.

use super::content_type::content_type_of;
use super::hex_dump::hex_dump;
use super::list::list_args;
use super::size_text::size_text;
use super::text;
use super::types::{BucketPart, GridFile, JsonRecord, bucket_request, file_of, text_of};
use crate::document::write::values::number_of;
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest};
use datardo_shared::feature::{
    Context, ContinuingRead, Decided, Failure, ReadFeature, ReadNext, ReadRequest, ReadStart, ReadStep, Reply,
};
use datardo_shared::js::{base64_decode, base64_encode, js_number_text};
use datardo_shared::json::{Json, to_json};
use serde::Serialize;
use serde_json::json;
use std::cmp::Ordering;

/// The bytes of a text or a binary file that are read: 256 KB.
pub const PREVIEW_BYTES: f64 = 262_144.0;

/// The largest image that is read whole: 4 MB.
pub const LARGEST_IMAGE: f64 = 4_194_304.0;

/// The bytes looked at for a zero byte, to tell a text from binary when the type does not say.
pub const SNIFFED_BYTES: usize = 8_192;

/// The bytes of a binary file shown as hex.
pub const HEX_BYTES: usize = 512;

/// The types shown as an image: an SVG among them is shown as a picture only, nothing in it is run or loaded.
pub const IMAGE_TYPES: [&str; 7] =
    ["image/png", "image/jpeg", "image/gif", "image/webp", "image/bmp", "image/x-icon", "image/svg+xml"];

fn is_image_type(type_: Option<&str>) -> bool {
    type_.is_some_and(|type_| IMAGE_TYPES.contains(&type_))
}

/// What the inspector shows of a file.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum Preview {
    /// The file no longer exists.
    Gone {
        /// What is shown.
        message: String,
    },
    /// An image too large to be read.
    TooLarge {
        /// What is shown.
        message: String,
    },
    /// The whole image, its bytes as base64, to be shown as a picture of its type and nothing else.
    Image {
        /// Its type.
        content_type: String,
        /// Its bytes, as base64.
        base64: String,
    },
    /// A text, cut after the bytes read when the file has more; `note` says so.
    Text {
        /// The text.
        text: String,
        /// Whether it is cut.
        cut: bool,
        /// What says it is cut.
        #[serde(skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    },
    /// The hex dump of the first 512 bytes, under its title.
    Binary {
        /// The title.
        title: String,
        /// The hex dump.
        hex: String,
        /// Whether the file has more bytes.
        cut: bool,
    },
}

/// What a round answers: the preview, or the files document to read the chunks of.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum PreviewRead {
    /// The preview.
    Preview {
        /// The preview.
        preview: Preview,
    },
    /// The files document whose chunks are read next.
    Chunks {
        /// The files document.
        file: JsonRecord,
    },
}

/// The type of a file: the one its files document declares, else the one of its extension (`gridfs.content-type`).
#[must_use]
pub fn preview_type(file: &GridFile) -> Option<&str> {
    file.content_type.as_deref().or_else(|| content_type_of(&file.filename))
}

/// Whether a type is a text type: it starts with `text/`, or has `json`, `xml`, `yaml` or `javascript` in it.
#[must_use]
pub fn is_text_type(type_: Option<&str>) -> bool {
    type_.is_some_and(|type_| {
        type_.starts_with("text/") || ["json", "xml", "yaml", "javascript"].iter().any(|part| type_.contains(part))
    })
}

/// How many bytes of the file are read: all of an image, the first 256 KB of anything else.
#[must_use]
pub fn bytes_wanted(file: &GridFile) -> f64 {
    if is_image_type(preview_type(file)) { file.length } else { file.length.min(PREVIEW_BYTES) }
}

/// How many chunks hold the bytes wanted: for a file with chunks of 255 KB, 2 for its first 256 KB.
#[must_use]
pub fn chunks_wanted(file: &GridFile) -> f64 {
    let wanted = bytes_wanted(file);
    if wanted == 0.0 || file.chunk_size <= 0.0 { 0.0 } else { (wanted / file.chunk_size).ceil() }
}

/// The preview the files document gives without its chunks: none of a file of 0 bytes, none of a large image.
#[must_use]
pub fn preview_without_chunks(file: &GridFile) -> Option<Preview> {
    if file.length == 0.0 {
        return Some(Preview::Text { text: String::new(), cut: false, note: None });
    }
    if is_image_type(preview_type(file)) && file.length > LARGEST_IMAGE {
        return Some(Preview::TooLarge { message: text::inspector::too_large(&size_text(LARGEST_IMAGE)) });
    }
    None
}

fn file_of_args(args: &Json) -> Option<&JsonRecord> {
    args.as_object()?.get("file")?.as_object()
}

/// A whole count of a JavaScript number, for the `limit` of a request.
fn whole_count(value: f64) -> u64 {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let count = value.max(0.0) as u64;
    count
}

/// Feature: gridfs.preview — the files document, or the chunks that hold the bytes wanted.
///
/// # Errors
/// Never.
pub fn request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let asked = list_args(args);
    let request = match file_of_args(args) {
        None => {
            let id = args.as_object().and_then(|fields| fields.get("id")).cloned().unwrap_or(Json::Null);
            bucket_request(&asked.at, BucketPart::Files, "findOne", vec![json!({ "_id": id })], None)
        }
        Some(document) => {
            let file = file_of(document);
            let wanted = chunks_wanted(&file);
            let options =
                json!({ "sort": { "n": { "$numberInt": "1" } }, "limit": { "$numberInt": js_number_text(wanted) } });
            bucket_request(
                &asked.at,
                BucketPart::Chunks,
                "find",
                vec![json!({ "files_id": file.id }), options],
                Some(whole_count(wanted)),
            )
        }
    };
    Ok(ReadStart::Request(ReadRequest::Engine {
        requests: vec![ConnectionRequest { connection: asked.at.connection, request: EngineRequest::Mongodb(request) }],
        failed_requests: None,
    }))
}

/// The bytes of a chunk's `data`, canonical Extended JSON binary; none when it has no `$binary`.
///
/// # Errors
/// When its base64 cannot be read, where `atob` throws.
pub fn chunk_bytes(chunk: &JsonRecord) -> Result<Vec<u8>, Failure> {
    let binary =
        chunk.get("data").and_then(Json::as_object).and_then(|data| data.get("$binary")).and_then(Json::as_object);
    match binary.and_then(|binary| text_of(binary, "base64")) {
        None => Ok(Vec::new()),
        Some(base64) => base64_decode(base64).ok_or_else(|| Failure::new("Invalid character")),
    }
}

/// The bytes of the chunks, in the order of `n`, joined, and no more than `most`.
///
/// # Errors
/// When the base64 of a chunk cannot be read.
pub fn joined_chunks(chunks: &[&JsonRecord], most: f64) -> Result<Vec<u8>, Failure> {
    let mut ordered: Vec<&JsonRecord> = chunks.to_vec();
    let n = |chunk: &JsonRecord| number_of(chunk.get("n")).unwrap_or(0.0);
    ordered.sort_by(|one, other| n(one).partial_cmp(&n(other)).unwrap_or(Ordering::Equal));
    let parts = ordered.into_iter().map(chunk_bytes).collect::<Result<Vec<_>, _>>()?;
    let length = parts.iter().map(Vec::len).sum::<usize>();
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let length = most.max(0.0).min(length as f64) as usize;
    let mut all = Vec::with_capacity(length);
    for part in parts {
        let room = length - all.len();
        all.extend_from_slice(part.get(..room.min(part.len())).unwrap_or_default());
    }
    Ok(all)
}

/// The bytes without the last character when the cut fell in the middle of it, so that no `�` ends the text.
#[must_use]
pub fn trimmed_utf8(bytes: &[u8]) -> &[u8] {
    let length = bytes.len();
    // `start` counts from 1, so that 0 is JavaScript's -1.
    let byte = |start: usize| bytes.get(start - 1).copied().unwrap_or(0);
    let mut start = length;
    while start >= 1 && start + 3 > length && (byte(start) & 0xc0) == 0x80 {
        start -= 1;
    }
    if start == 0 {
        return bytes;
    }
    let lead = byte(start);
    if lead < 0xc0 {
        return bytes;
    }
    let character = if lead >= 0xf0 {
        4
    } else if lead >= 0xe0 {
        3
    } else {
        2
    };
    if start - 1 + character > length { bytes.get(..start - 1).unwrap_or(bytes) } else { bytes }
}

/// The bytes as UTF-8, a byte that starts no character read as U+FFFD and a byte order mark kept (`TextDecoder` with
/// `ignoreBOM`).
fn lenient(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// The bytes as UTF-8, a byte order mark kept, or `None` when they are not valid.
fn strict_text(bytes: &[u8]) -> Option<String> {
    std::str::from_utf8(bytes).ok().map(str::to_owned)
}

/// The bytes as base64.
#[must_use]
pub fn base64_of(bytes: &[u8]) -> String {
    base64_encode(bytes)
}

fn text_preview(file: &GridFile, decoded: String, cut: bool) -> Preview {
    let note = cut.then(|| text::inspector::cut(&size_text(PREVIEW_BYTES), &size_text(file.length)));
    Preview::Text { text: decoded, cut, note }
}

/// Feature: gridfs.preview — what the bytes read of a file are: an image, a text or binary.
#[must_use]
pub fn preview_of(file: &GridFile, bytes: &[u8]) -> Preview {
    let type_ = preview_type(file);
    if let Some(image) = type_.filter(|type_| IMAGE_TYPES.contains(type_)) {
        return Preview::Image { content_type: image.to_owned(), base64: base64_of(bytes) };
    }
    #[allow(clippy::cast_precision_loss)]
    let cut = file.length > bytes.len() as f64;
    let kept = if cut { trimmed_utf8(bytes) } else { bytes };
    if is_text_type(type_) {
        return text_preview(file, lenient(kept), cut);
    }
    let sniffed = bytes.get(..SNIFFED_BYTES.min(bytes.len())).unwrap_or(bytes);
    let decoded = if sniffed.contains(&0) { None } else { strict_text(kept) };
    if let Some(decoded) = decoded {
        return text_preview(file, decoded, cut);
    }
    #[allow(clippy::cast_precision_loss)]
    let more = file.length > HEX_BYTES as f64;
    #[allow(clippy::cast_precision_loss)]
    let title = if more { text::inspector::binary_cut(HEX_BYTES as f64) } else { text::inspector::BINARY.to_owned() };
    Preview::Binary { title, hex: hex_dump(bytes.get(..HEX_BYTES.min(bytes.len())).unwrap_or(bytes)), cut: more }
}

/// The preview of a round, or the files document whose chunks are read next, from the reply of the round.
///
/// # Errors
/// When the base64 of a chunk cannot be read.
pub fn preview_read(replies: &[Json], args: &Json) -> Result<PreviewRead, Failure> {
    let reply = replies.first();
    let Some(document) = file_of_args(args) else {
        let Some(Json::Object(reply)) = reply else {
            return Ok(PreviewRead::Preview { preview: Preview::Gone { message: text::GONE.to_owned() } });
        };
        return Ok(match preview_without_chunks(&file_of(reply)) {
            None => PreviewRead::Chunks { file: reply.clone() },
            Some(preview) => PreviewRead::Preview { preview },
        });
    };
    let file = file_of(document);
    let chunks: Vec<&JsonRecord> = match reply {
        Some(Json::Array(items)) => items.iter().filter_map(Json::as_object).collect(),
        _ => Vec::new(),
    };
    Ok(PreviewRead::Preview { preview: preview_of(&file, &joined_chunks(&chunks, bytes_wanted(&file))?) })
}

/// Feature: gridfs.preview — the preview of a round, or the files document whose chunks are read next.
///
/// # Errors
/// When the base64 of a chunk cannot be read.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    let replies: Vec<Json> = replies.iter().map(Reply::to_json).collect();
    Ok(to_json(&preview_read(&replies, args)?))
}

/// The arguments of the second round, the files document of the first.
#[must_use]
pub fn chunks_round_args(first: &Json, file: &JsonRecord) -> Json {
    let mut args = first.as_object().cloned().unwrap_or_default();
    args.insert("file".to_owned(), Json::Object(file.clone()));
    Json::Object(args)
}

/// Feature: gridfs.preview — after the files document, the chunks it needs are read in the core, the same read going
/// on (D84); nothing is sent to the window until the preview. A preview, from either round, ends the read.
#[must_use]
pub fn next(_context: &Context, result: &Json, args: &Json) -> ReadStep {
    match (result.get("kind").and_then(Json::as_str), result.get("file")) {
        (Some("chunks"), Some(Json::Object(file))) => {
            ReadStep { delta: Json::Null, next: ReadNext::Continue(chunks_round_args(args, file)) }
        }
        _ => ReadStep { delta: result.clone(), next: ReadNext::End },
    }
}

/// The feature, as the runner starts it.
pub const FEATURE: ContinuingRead =
    ContinuingRead { read: ReadFeature { id: "gridfs.preview", request, parse, after: None }, next };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gridfs::testing::{assert_match, context, grid_file, local, logo_id, mongo_requests, recorded};

    fn bucket_with_logo() -> Json {
        json!({ "connection": local().saved.id, "database": "shop", "bucket": "fs", "id": logo_id() })
    }

    /// A files document of `length` bytes, with chunks of 255 KB.
    fn document(filename: &str, length: usize, content_type: Option<&str>) -> Json {
        let mut document = json!({
            "_id": logo_id(),
            "filename": filename,
            "length": { "$numberLong": length.to_string() },
            "chunkSize": { "$numberInt": "261120" },
        });
        if let (Some(content_type), Json::Object(fields)) = (content_type, &mut document) {
            fields.insert("metadata".to_owned(), json!({ "contentType": content_type }));
        }
        document
    }

    /// The chunks of bytes, each of 255 KB, as the server returns them.
    fn chunks_of(bytes: &[u8]) -> Json {
        Json::Array(
            bytes
                .chunks(261_120)
                .enumerate()
                .map(|(n, part)| {
                    json!({
                        "n": { "$numberInt": n.to_string() },
                        "data": { "$binary": { "base64": base64_of(part), "subType": "00" } },
                    })
                })
                .collect(),
        )
    }

    fn read_of(replies: &[Json], args: &Json) -> PreviewRead {
        match preview_read(replies, args) {
            Ok(read) => read,
            Err(failure) => panic!("failed: {failure}"),
        }
    }

    /// The preview of a file of these bytes, through both rounds of the read.
    fn preview_through(files: Json, bytes: &[u8]) -> Preview {
        let args = bucket_with_logo();
        let file = match read_of(&[files], &args) {
            PreviewRead::Preview { preview } => return preview,
            PreviewRead::Chunks { file } => file,
        };
        let second = chunks_round_args(&args, &file);
        let limit = mongo_requests(request(&context("gridfs.preview"), &second))[0]["limit"].as_u64().unwrap_or(0);
        let wanted = usize::try_from(limit).unwrap_or(0) * 261_120;
        match read_of(&[chunks_of(bytes.get(..wanted.min(bytes.len())).unwrap_or(bytes))], &second) {
            PreviewRead::Preview { preview } => preview,
            PreviewRead::Chunks { .. } => panic!("Expected a preview"),
        }
    }

    fn filled(length: usize, byte: u8) -> Vec<u8> {
        vec![byte; length]
    }

    fn kind(preview: &Preview) -> Json {
        to_json(preview)["kind"].clone()
    }

    mod gridfs_preview {
        use super::*;

        #[test]
        fn reads_the_files_document_then_the_chunks_of_the_file_sorted_by_n() {
            let args = bucket_with_logo();
            assert_match(
                &mongo_requests(request(&context("gridfs.preview"), &args))[0],
                &json!({ "collection": "fs.files", "method": "findOne", "arguments": [{ "_id": logo_id() }] }),
            );
            let PreviewRead::Chunks { file } = read_of(&[recorded("findOne")], &args) else {
                panic!("Expected the chunks to be read");
            };
            let second = chunks_round_args(&args, &file);
            let chunks = &mongo_requests(request(&context("gridfs.preview"), &second))[0];
            assert_match(chunks, &json!({ "collection": "fs.chunks", "method": "find", "limit": 2 }));
            assert_eq!(chunks["arguments"][0], json!({ "files_id": logo_id() }));
            assert_eq!(
                to_json(&read_of(&[recorded("chunks")], &second)),
                json!({ "kind": "preview", "preview": { "kind": "text", "text": "Hello, GridFS!\n", "cut": false } })
            );
        }

        #[test]
        fn reads_the_chunks_in_the_core_after_the_files_document_and_sends_the_preview_only() {
            let args = bucket_with_logo();
            let first = to_json(&read_of(&[recorded("findOne")], &args));
            let step = next(&context("gridfs.preview"), &first, &args);
            assert_eq!(step.delta, Json::Null);
            let ReadNext::Continue(second) = step.next else {
                panic!("Expected the chunks to be read next");
            };
            assert_eq!(second["id"], args["id"]);
            assert_eq!(second["file"], first["file"]);
            let preview = to_json(&read_of(&[recorded("chunks")], &second));
            let last = next(&context("gridfs.preview"), &preview, &second);
            assert_eq!((last.delta, last.next), (preview, ReadNext::End));
        }

        #[test]
        fn ends_at_once_when_the_files_document_gives_the_preview() {
            let args = bucket_with_logo();
            let gone = to_json(&read_of(&[Json::Null], &args));
            let step = next(&context("gridfs.preview"), &gone, &args);
            assert_eq!((step.delta, step.next), (gone, ReadNext::End));
        }

        #[test]
        fn says_the_file_no_longer_exists() {
            assert_eq!(
                to_json(&read_of(&[recorded("findOne-missing")], &bucket_with_logo())),
                json!({ "kind": "preview", "preview": { "kind": "gone", "message": "The file no longer exists." } })
            );
        }

        #[test]
        fn gives_the_results_of_the_examples() {
            assert_eq!(
                kind(&preview_through(document("logo.png", 12_288, Some("image/png")), &filled(12_288, 1))),
                json!("image")
            );
            assert_eq!(
                to_json(&preview_through(document("scan.png", 5 * 1_048_576, None), &[])),
                json!({ "kind": "too-large", "message": "The image is larger than 4.0 MB: Open shows it." })
            );
            assert_match(
                &preview_through(document("notes.txt", 1024, None), &filled(1024, 0x61)),
                &json!({ "kind": "text", "cut": false }),
            );
            assert_match(
                &preview_through(document("data.json", 3_355_443, Some("application/json")), &filled(3_355_443, 0x20)),
                &json!({ "kind": "text", "cut": true, "note": "The first 256 KB of 3.2 MB: Open shows the whole file." }),
            );
            assert_match(
                &preview_through(document("export.csv", 3, Some("text/csv")), &[0x61, 0xff, 0x62]),
                &json!({ "kind": "text", "text": "a\u{fffd}b" }),
            );
            assert_match(
                &preview_through(document("README", 6, None), b"Hello\n"),
                &json!({ "kind": "text", "text": "Hello\n" }),
            );
            assert_match(
                &preview_through(document("blob", 4, None), &[0, 1, 2, 3]),
                &json!({ "kind": "binary", "title": "Binary file", "cut": false }),
            );
            assert_match(
                &preview_through(document("latin1.dat", 3, None), &[0x63, 0xe9, 0x74]),
                &json!({ "kind": "binary" }),
            );
            let zip =
                preview_through(document("archive.zip", 2_097_152, Some("application/zip")), &filled(2_097_152, 0));
            assert_match(&zip, &json!({ "kind": "binary", "title": "Binary file: the first 512 bytes", "cut": true }));
            let lines = match &zip {
                Preview::Binary { hex, .. } => hex.split('\n').count(),
                _ => 0,
            };
            assert_eq!(lines, 32);
            assert_eq!(
                to_json(&preview_through(document("empty", 0, None), &[])),
                json!({ "kind": "text", "text": "", "cut": false })
            );
        }

        #[test]
        fn reads_two_chunks_of_data_json_of_3_2_mb_and_no_more() {
            let file = grid_file(json!({
                "filename": "data.json",
                "length": { "$numberLong": "3355443" },
                "metadata": { "contentType": "application/json" },
            }));
            assert_eq!(chunks_wanted(&file), 2.0);
        }

        #[test]
        fn ends_a_text_cut_in_the_middle_of_e_before_it() {
            let mut bytes = filled(262_145, 0x61);
            bytes[262_143] = 0xc3;
            bytes[262_144] = 0xa9;
            let shown = preview_through(document("notes.txt", 262_145, Some("text/plain")), &bytes);
            let Preview::Text { text, .. } = shown else {
                panic!("Expected a text");
            };
            assert!(text.ends_with('a') && !text.contains('\u{fffd}'));
            assert_eq!(text.encode_utf16().count(), 262_143);
        }

        #[test]
        fn shows_an_image_of_exactly_4_mb_and_does_not_read_one_byte_more() {
            assert_eq!(
                kind(&preview_through(document("big.png", 4_194_304, Some("image/png")), &filled(4_194_304, 7))),
                json!("image")
            );
            assert_eq!(
                kind(&preview_through(document("big.png", 4_194_305, Some("image/png")), &[])),
                json!("too-large")
            );
        }

        #[test]
        fn gives_an_svg_as_an_image_of_its_type_only() {
            let svg = b"<svg><script>alert(1)</script></svg>";
            assert_match(
                &preview_through(document("picture.svg", svg.len(), None), svg),
                &json!({ "kind": "image", "contentType": "image/svg+xml" }),
            );
        }

        #[test]
        fn works_on_a_read_only_connection_it_is_a_read() {
            let feature: ReadFeature = FEATURE.read;
            assert_eq!(feature.id, "gridfs.preview");
        }
    }
}
