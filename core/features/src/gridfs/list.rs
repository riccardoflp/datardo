//! Ported from `src/features/gridfs/list.ts`
//! Feature: gridfs.list
//!
//! A page of the files of a bucket, sent together: `db.fs.files.find(<filter>).sort({ uploadDate: -1, _id: -1
//! }).skip(0).limit(100)` and `db.fs.files.aggregate([{ $match: <filter> }, { $group: { _id: null, n: { $sum: 1 },
//! bytes: { $sum: "$length" } } }])`, the number of files that match and their bytes. The sort is by `filename`,
//! `length` or `uploadDate`, then by `_id` in the same direction, so that files with the same value keep one order
//! from page to page. Started with `{ connection, database, bucket, filter, sort, descending, page }`, `page` counting
//! from 0; a filter that cannot be read is refused with its message (`/filter`), which the page shows in place of the
//! table.
//!
//! `gridfs.list:file`, read by the features that act on one file, is the files document of an `_id`, or `null` when
//! the file no longer exists. Ported from Mongoster's `load` and `toFile`.

use super::filter::{FilesFilter, files_filter};
use super::types::{BucketPart, BucketRef, GridFile, JsonRecord, bucket_request, file_of, text_of};
use crate::document::write::values::number_of;
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest};
use datardo_shared::feature::{Context, Decided, ReadFeature, ReadRequest, ReadStart, Reply, refuse};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::js_number_text;
use datardo_shared::json::{Json, js_number, serialize_js_number, to_json};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// A page has 100 files.
pub const PAGE_FILES: u64 = 100;

/// What the files are sorted by.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SortField {
    /// `filename`.
    Filename,
    /// `length`.
    Length,
    /// `uploadDate`.
    UploadDate,
}

impl SortField {
    /// The field as the files document names it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Filename => "filename",
            Self::Length => "length",
            Self::UploadDate => "uploadDate",
        }
    }
}

/// The sort of the page: by a column, descending or not. The page starts with the newest first.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct FilesSort {
    /// The column.
    pub field: SortField,
    /// Whether it is descending.
    pub descending: bool,
}

/// The sort a page starts with: **Uploaded**, the newest first.
pub const STARTING_SORT: FilesSort = FilesSort { field: SortField::UploadDate, descending: true };

/// What a page of files is read with.
#[derive(Clone, PartialEq, Debug)]
pub struct ListArgs {
    /// The bucket.
    pub at: BucketRef,
    /// The text of the filter.
    pub filter: String,
    /// The sort.
    pub sort: FilesSort,
    /// The page, counting from 0.
    pub page: f64,
}

/// What the read returns: the files of the page, and the number and the bytes of all those that match.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct FilesPage {
    /// The files of the page.
    pub files: Vec<GridFile>,
    /// How many files match.
    #[serde(serialize_with = "serialize_js_number")]
    pub total: f64,
    /// Their bytes.
    #[serde(serialize_with = "serialize_js_number")]
    pub bytes: f64,
}

fn sort_field_of(value: Option<&Json>) -> SortField {
    match value.and_then(Json::as_str) {
        Some("filename") => SortField::Filename,
        Some("length") => SortField::Length,
        _ => SortField::UploadDate,
    }
}

/// The arguments as the read takes them.
#[must_use]
pub fn list_args(args: &Json) -> ListArgs {
    let empty = JsonRecord::new();
    let fields = args.as_object().unwrap_or(&empty);
    let page = fields.get("page").and_then(Json::as_f64).map_or(0.0, |page| page.floor().max(0.0));
    let sort_field = sort_field_of(fields.get("sort"));
    ListArgs {
        at: BucketRef {
            connection: ConnectionId::from(text_of(fields, "connection").unwrap_or_default()),
            database: text_of(fields, "database").unwrap_or_default().to_owned(),
            bucket: text_of(fields, "bucket").unwrap_or_default().to_owned(),
        },
        filter: text_of(fields, "filter").unwrap_or_default().to_owned(),
        sort: FilesSort {
            field: sort_field,
            descending: fields.get("descending").and_then(Json::as_bool).unwrap_or(sort_field != SortField::Filename),
        },
        page,
    }
}

/// The arguments of a read, as the page sends them.
#[must_use]
pub fn list_args_json(args: &ListArgs) -> Json {
    json!({
        "connection": args.at.connection,
        "database": args.at.database,
        "bucket": args.at.bucket,
        "filter": args.filter,
        "sort": args.sort.field.as_str(),
        "descending": args.sort.descending,
        "page": js_number(args.page),
    })
}

/// `{ uploadDate: -1, _id: -1 }`: the column, then `_id` in the same direction.
#[must_use]
pub fn sort_document(sort: FilesSort) -> Json {
    let direction = json!({ "$numberInt": if sort.descending { "-1" } else { "1" } });
    let mut document = JsonRecord::new();
    document.insert(sort.field.as_str().to_owned(), direction.clone());
    document.insert("_id".to_owned(), direction);
    Json::Object(document)
}

/// The pipeline that counts the files that match and sums their bytes.
#[must_use]
pub fn totals_pipeline(filter: &Json) -> Json {
    json!([
        { "$match": filter },
        { "$group": { "_id": null, "n": { "$sum": { "$numberInt": "1" } }, "bytes": { "$sum": "$length" } } },
    ])
}

/// Feature: gridfs.list — the `find` of the page and the `aggregate` of the totals, with the same filter.
///
/// # Errors
/// Never: a filter that cannot be read is a refusal.
pub fn request(context: &Context, args: &Json) -> Decided<ReadStart> {
    let asked = list_args(args);
    let filter = match files_filter(&asked.filter, context.now) {
        FilesFilter::Filter(filter) => filter,
        FilesFilter::Problem(message) => return Ok(ReadStart::Outcome(refuse("gridfs.list/filter", message))),
    };
    #[allow(clippy::cast_precision_loss)]
    let skip = asked.page * PAGE_FILES as f64;
    let options = json!({
        "sort": sort_document(asked.sort),
        "skip": { "$numberInt": js_number_text(skip) },
        "limit": { "$numberInt": PAGE_FILES.to_string() },
    });
    let find = bucket_request(&asked.at, BucketPart::Files, "find", vec![filter.clone(), options], Some(PAGE_FILES));
    let totals = bucket_request(&asked.at, BucketPart::Files, "aggregate", vec![totals_pipeline(&filter)], None);
    Ok(ReadStart::Request(ReadRequest::Engine {
        requests: vec![
            ConnectionRequest { connection: asked.at.connection.clone(), request: EngineRequest::Mongodb(find) },
            ConnectionRequest { connection: asked.at.connection.clone(), request: EngineRequest::Mongodb(totals) },
        ],
        failed_requests: None,
    }))
}

fn documents_of(reply: Option<&Json>) -> Vec<&JsonRecord> {
    match reply {
        Some(Json::Array(items)) => items.iter().filter_map(Json::as_object).collect(),
        _ => Vec::new(),
    }
}

/// The files of the page, and the number and the bytes of all that match, from the replies of the `find` and the
/// `aggregate`; 0 and 0 for none.
#[must_use]
pub fn files_page(replies: &[Json]) -> FilesPage {
    let group = documents_of(replies.get(1)).first().copied();
    FilesPage {
        files: documents_of(replies.first()).into_iter().map(file_of).collect(),
        total: number_of(group.and_then(|group| group.get("n"))).unwrap_or(0.0),
        bytes: number_of(group.and_then(|group| group.get("bytes"))).unwrap_or(0.0),
    }
}

/// Feature: gridfs.list — the files of the page, and the number and the bytes of all that match; 0 and 0 for none.
///
/// # Errors
/// Never.
pub fn parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    let replies: Vec<Json> = replies.iter().map(Reply::to_json).collect();
    Ok(to_json(&files_page(&replies)))
}

/// The last page that has files, counting from 0: the page shown when one beyond the end is asked for.
#[must_use]
pub fn last_page(total: f64) -> f64 {
    #[allow(clippy::cast_precision_loss)]
    let pages = (total / PAGE_FILES as f64).ceil();
    (pages - 1.0).max(0.0)
}

/// The page to read again when the one read is beyond the end (files were deleted meanwhile); `None` otherwise.
#[must_use]
pub fn page_to_read_again(page: f64, read: &FilesPage) -> Option<f64> {
    (read.files.is_empty() && page > 0.0 && read.total > 0.0).then(|| page.min(last_page(read.total)))
}

/// The identifier of the read of one file by its `_id`.
pub const FILE_READ_ID: &str = "gridfs.list:file";

/// The arguments of the read of one file.
#[must_use]
pub fn file_read_args(place: &BucketRef, id: &Json) -> Json {
    json!({ "connection": place.connection, "database": place.database, "bucket": place.bucket, "id": id })
}

fn file_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let asked = list_args(args);
    let id = args.as_object().and_then(|fields| fields.get("id")).cloned().unwrap_or(Json::Null);
    let find = bucket_request(&asked.at, BucketPart::Files, "findOne", vec![json!({ "_id": id })], None);
    Ok(ReadStart::Request(ReadRequest::Engine {
        requests: vec![ConnectionRequest { connection: asked.at.connection, request: EngineRequest::Mongodb(find) }],
        failed_requests: None,
    }))
}

fn file_parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(match replies.first().map(Reply::to_json) {
        Some(Json::Object(document)) => to_json(&file_of(&document)),
        _ => Json::Null,
    })
}

/// `gridfs.list:file`: `db.fs.files.findOne({ _id: … })`, the file, or `null` when it no longer exists.
pub const FILE_READ: ReadFeature =
    ReadFeature { id: FILE_READ_ID, request: file_request, parse: file_parse, after: None };

/// The file a read of `gridfs.list:file` answered, under a key of a feature's answers; `None` when it is gone.
#[must_use]
pub fn read_file_of(value: Option<&Json>) -> Option<GridFile> {
    value?.as_object()?.get("document")?.as_object().map(file_of)
}

/// The feature, as the runner starts it.
pub const FEATURE: ReadFeature = ReadFeature { id: "gridfs.list", request, parse, after: None };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gridfs::testing::{
        assert_match, context, grid_file_json, local, logo_id, mongo_requests, outcome, recorded, refusal_of,
    };
    use crate::gridfs::types::{BucketRef, file_of};

    fn bucket(more: Json) -> Json {
        let mut args = json!({ "connection": local().saved.id, "database": "shop", "bucket": "fs" });
        if let (Json::Object(args), Json::Object(more)) = (&mut args, more) {
            args.extend(more);
        }
        args
    }

    fn replies(names: &[&str]) -> Vec<Reply> {
        names.iter().map(|name| Reply::Mongo(recorded(name))).collect()
    }

    mod gridfs_list {
        use super::*;

        #[test]
        fn sends_the_first_page_sorted_by_the_newest_first_and_the_totals() {
            let requests =
                mongo_requests(request(&context("gridfs.list"), &bucket(json!({ "filter": "", "page": 0 }))));
            assert_match(
                &requests[0],
                &json!({
                    "database": "shop",
                    "collection": "fs.files",
                    "method": "find",
                    "arguments": [
                        {},
                        {
                            "sort": { "uploadDate": { "$numberInt": "-1" }, "_id": { "$numberInt": "-1" } },
                            "skip": { "$numberInt": "0" },
                            "limit": { "$numberInt": "100" },
                        },
                    ],
                    "limit": 100,
                }),
            );
            assert_match(
                &requests[1],
                &json!({
                    "collection": "fs.files",
                    "method": "aggregate",
                    "arguments": [[
                        { "$match": {} },
                        { "$group": { "_id": null, "n": { "$sum": { "$numberInt": "1" } }, "bytes": { "$sum": "$length" } } },
                    ]],
                }),
            );
        }

        #[test]
        fn sends_the_second_page_sorted_by_name_ascending() {
            let args = bucket(json!({ "filter": "", "sort": "filename", "descending": false, "page": 1 }));
            let requests = mongo_requests(request(&context("gridfs.list"), &args));
            assert_eq!(
                requests[0]["arguments"][1],
                json!({
                    "sort": { "filename": { "$numberInt": "1" }, "_id": { "$numberInt": "1" } },
                    "skip": { "$numberInt": "100" },
                    "limit": { "$numberInt": "100" },
                })
            );
        }

        #[test]
        fn puts_the_filter_in_both_the_find_and_the_match() {
            let requests =
                mongo_requests(request(&context("gridfs.list"), &bucket(json!({ "filter": "logo", "page": 0 }))));
            let filter = json!({ "filename": { "$regex": "logo", "$options": "i" } });
            assert_eq!(requests[0]["arguments"][0], filter);
            assert_eq!(requests[1]["arguments"][0][0], json!({ "$match": filter }));
        }

        #[test]
        fn refuses_a_filter_that_cannot_be_read() {
            let started = request(&context("gridfs.list"), &bucket(json!({ "filter": "{ length: ", "page": 0 })));
            let refused = match started {
                Ok(ReadStart::Outcome(refused)) => Ok(refused),
                Ok(ReadStart::Request(_)) => panic!("Expected a refusal"),
                Err(failure) => Err(failure),
            };
            assert_eq!(refusal_of(refused)["code"], json!("gridfs.list/filter"));
        }

        #[test]
        fn takes_the_type_from_the_metadata_else_from_the_top_of_the_document() {
            let page = files_page(&[recorded("files-page"), recorded("files-totals")]);
            let types: Vec<(String, Option<String>)> =
                page.files.iter().map(|file| (file.filename.clone(), file.content_type.clone())).collect();
            assert_eq!(
                types,
                [
                    ("notes.txt".to_owned(), Some("text/plain".to_owned())),
                    ("README".to_owned(), None),
                    ("old.gif".to_owned(), Some("image/gif".to_owned())),
                    ("blob".to_owned(), None),
                ]
            );
            let mut document = page.files[2].document.clone();
            document.insert("metadata".to_owned(), json!({ "contentType": "image/png" }));
            assert_eq!(file_of(&document).content_type.as_deref(), Some("image/png"));
        }

        #[test]
        fn returns_an_id_that_is_a_string_a_number_or_a_uuid_with_its_type() {
            let page = files_page(&[recorded("files-page"), recorded("files-totals")]);
            let ids: Vec<Json> = page.files.iter().map(|file| file.id.clone()).collect();
            assert_eq!(
                ids,
                [
                    logo_id(),
                    json!("readme"),
                    json!({ "$numberInt": "7" }),
                    json!({ "$binary": { "base64": "ASNFZ4mrze8BI0VniavN7w==", "subType": "04" } }),
                ]
            );
            let texts: Vec<&str> = page.files.iter().map(|file| file.id_text.as_str()).collect();
            assert_eq!(
                texts,
                [
                    "ObjectId(\"65f1c0ffee0000000000a2c1\")",
                    "\"readme\"",
                    "7",
                    "UUID(\"01234567-89ab-cdef-0123-456789abcdef\")",
                ]
            );
            assert_eq!((page.total, page.bytes), (4.0, 28.0));
            assert_match(&page.files[0], &json!({ "length": 15, "chunkSize": 8, "uploadDate": 1_795_006_931_000_i64 }));
            let place =
                BucketRef { connection: local().saved.id, database: "shop".to_owned(), bucket: "fs".to_owned() };
            let read = (FILE_READ.request)(&context("gridfs.list"), &file_read_args(&place, &page.files[3].id));
            assert_eq!(mongo_requests(read)[0]["arguments"], json!([{ "_id": page.files[3].id }]));
        }

        #[test]
        fn returns_no_file_0_files_and_0_bytes_for_an_empty_bucket() {
            assert_eq!(
                to_json(&files_page(&[recorded("empty-files-page"), recorded("empty-totals")])),
                json!({ "files": [], "total": 0, "bytes": 0 })
            );
        }

        #[test]
        fn reads_the_last_page_again_when_the_one_asked_is_beyond_the_end() {
            let empty = |total: f64| FilesPage { files: Vec::new(), total, bytes: 0.0 };
            assert_eq!(page_to_read_again(12.0, &empty(1200.0)), Some(11.0));
            assert_eq!(page_to_read_again(0.0, &empty(0.0)), None);
        }

        #[test]
        fn reads_one_file_by_its_id_and_null_once_it_is_gone() {
            assert_match(
                &outcome((FILE_READ.parse)(&replies(&["findOne"]), &Json::Null)),
                &json!({ "filename": "notes.txt", "id": logo_id() }),
            );
            assert_eq!(outcome((FILE_READ.parse)(&replies(&["findOne-missing"]), &Json::Null)), Json::Null);
            assert!(read_file_of(Some(&grid_file_json(json!({})))).is_some());
        }
    }
}
