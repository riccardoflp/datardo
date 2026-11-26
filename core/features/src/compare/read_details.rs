//! Ported from `src/features/compare/read-details.ts`
//! Feature: compare.read-details
//!
//! Reads again, by `_id`, the documents of the differences the list shows, to say what differs in each:
//! `db.orders.find({ _id: { $in: [ … ] } })`, 500 `_id`s per query, on the left side for the first 300 different
//! documents and the first 300 only on the left, on the right side for the first 300 different and the first 300 only
//! on the right, both sides at the same time. The documents keep their BSON types and the order of their fields. Like
//! `compare.read`, it has no time limit: a comparison runs until it ends or is cancelled.
//!
//! Started with `{ mode, left, right, … }`:
//! - `details`, with `options` and `differences` (those of `compare.read`, in its order): the entries of the list;
//! - `selected`, with `side` and `id`: `db.orders.findOne({ _id: … })` on that side, for the inspector island;
//! - `documents`, with `side` and `ids`: the documents of that side, for the writes of `compare.copy-document` and
//!   `compare.make-like`, which read them before their confirmation.

use super::field_diff::{FieldRow, field_diff};
use super::pairing::pairing::equality_of;
use super::text;
use super::types::{
    ComparisonOptions, Difference, DifferenceKind, IDS_PER_QUERY, LONGEST_PREVIEW, SHOWN_PER_KIND, Side, SideRef,
    id_key, id_of_document, read_differences, read_options, read_side, side_json,
};
use crate::query::format::{Layout, formatted_value};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::feature::{Context, Decided, Failure, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::json::{Json, JsonObject, to_json};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// An entry of the list: the fields of a different document, or the text of a document on one side only.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum DetailEntry {
    /// A document on both sides, different.
    Different {
        /// Its `_id`.
        id: Json,
        /// The fields that differ.
        rows: Vec<FieldRow>,
        /// Their summary.
        summary: String,
    },
    /// A document only on the left.
    OnlyLeft {
        /// Its `_id`.
        id: Json,
        /// The document on one line.
        preview: String,
    },
    /// A document only on the right.
    OnlyRight {
        /// Its `_id`.
        id: Json,
        /// The document on one line.
        preview: String,
    },
}

impl DetailEntry {
    /// The kind of the difference.
    #[must_use]
    pub fn kind(&self) -> DifferenceKind {
        match self {
            Self::Different { .. } => DifferenceKind::Different,
            Self::OnlyLeft { .. } => DifferenceKind::OnlyLeft,
            Self::OnlyRight { .. } => DifferenceKind::OnlyRight,
        }
    }

    /// The `_id` of the document.
    #[must_use]
    pub fn id(&self) -> &Json {
        match self {
            Self::Different { id, .. } | Self::OnlyLeft { id, .. } | Self::OnlyRight { id, .. } => id,
        }
    }
}

/// The document of a selected row, or the sentence that says it is gone.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum SelectedDocument {
    /// The document.
    Document {
        /// The document, canonical Extended JSON.
        document: Json,
    },
    /// The document is gone.
    Gone {
        /// *The document no longer exists.*
        message: String,
    },
}

/// What the read is started with.
#[derive(Clone, PartialEq, Debug)]
pub enum DetailsArgs {
    /// The entries of the list.
    Details {
        /// The left side.
        left: SideRef,
        /// The right side.
        right: SideRef,
        /// The options of the comparison.
        options: ComparisonOptions,
        /// The differences of `compare.read`, in its order.
        differences: Vec<Difference>,
    },
    /// The document of a selected row.
    Selected {
        /// The side it is read on.
        on: SideRef,
        /// Its `_id`.
        id: Json,
    },
    /// The documents of a side, by their `_id`s.
    Documents {
        /// The side.
        on: SideRef,
        /// The `_id`s.
        ids: Vec<Json>,
    },
}

fn side_named(fields: Option<&JsonObject>, side: Option<&Json>) -> Decided<SideRef> {
    let named = side.and_then(Json::as_str).filter(|side| *side == "left" || *side == "right");
    named
        .and_then(|side| fields.and_then(|fields| fields.get(side)))
        .and_then(read_side)
        .ok_or_else(|| Failure::new("compare.read-details is started with the sides of the comparison."))
}

/// The arguments, which every caller gives whole.
///
/// # Errors
///
/// A failure when the arguments lack a side.
pub fn details_args(args: &Json) -> Decided<DetailsArgs> {
    let fields = args.as_object();
    let field = |key: &str| fields.and_then(|fields| fields.get(key));
    let left = Json::String("left".to_owned());
    let right = Json::String("right".to_owned());
    Ok(match field("mode").and_then(Json::as_str) {
        Some("selected") => DetailsArgs::Selected {
            on: side_named(fields, field("side"))?,
            id: field("id").cloned().unwrap_or(Json::Null),
        },
        Some("documents") => DetailsArgs::Documents {
            on: side_named(fields, field("side"))?,
            ids: field("ids").and_then(Json::as_array).cloned().unwrap_or_default(),
        },
        _ => DetailsArgs::Details {
            left: side_named(fields, Some(&left))?,
            right: side_named(fields, Some(&right))?,
            options: read_options(field("options").unwrap_or(&Json::Null)),
            differences: read_differences(field("differences").unwrap_or(&Json::Null)),
        },
    })
}

/// The arguments of a read of the documents of a side, by their `_id`s.
#[must_use]
pub fn documents_args(left: &SideRef, right: &SideRef, side: Side, ids: &[Json]) -> Json {
    json!({ "mode": "documents", "left": side_json(left), "right": side_json(right), "side": side, "ids": ids })
}

fn first_of(differences: &[Difference], kind: DifferenceKind) -> Vec<Json> {
    differences
        .iter()
        .filter(|difference| difference.kind == kind)
        .take(SHOWN_PER_KIND)
        .map(|difference| difference.id.clone())
        .collect()
}

/// The `_id`s read again on each side for the list.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ShownIds {
    /// On the left.
    pub left: Vec<Json>,
    /// On the right.
    pub right: Vec<Json>,
}

/// The `_id`s read again on each side for the list.
#[must_use]
pub fn shown_ids(differences: &[Difference]) -> ShownIds {
    let different = first_of(differences, DifferenceKind::Different);
    ShownIds {
        left: different.iter().cloned().chain(first_of(differences, DifferenceKind::OnlyLeft)).collect(),
        right: different.into_iter().chain(first_of(differences, DifferenceKind::OnlyRight)).collect(),
    }
}

fn find_by_ids(side: &SideRef, ids: &[Json]) -> ConnectionRequest {
    ConnectionRequest {
        connection: side.connection.clone(),
        request: EngineRequest::Mongodb(MongoRequest {
            database: side.database.clone(),
            collection: Some(side.collection.clone()),
            method: "find".to_owned(),
            arguments: vec![json!({ "_id": { "$in": ids } })],
            limit: Some(ids.len() as u64),
            time_limit_ms: None,
            session: None,
        }),
    }
}

fn find_one(side: &SideRef, id: &Json) -> ConnectionRequest {
    ConnectionRequest {
        connection: side.connection.clone(),
        request: EngineRequest::Mongodb(MongoRequest {
            database: side.database.clone(),
            collection: Some(side.collection.clone()),
            method: "findOne".to_owned(),
            arguments: vec![json!({ "_id": id })],
            limit: None,
            time_limit_ms: None,
            session: None,
        }),
    }
}

fn by_ids(side: &SideRef, ids: &[Json]) -> Vec<ConnectionRequest> {
    ids.chunks(IDS_PER_QUERY).map(|each| find_by_ids(side, each)).collect()
}

/// Feature: compare.read-details — the queries by `_id`, 500 `_id`s each, left side first.
///
/// # Errors
///
/// A failure when the arguments lack a side.
pub fn request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let requests = match details_args(args)? {
        DetailsArgs::Selected { on, id } => vec![find_one(&on, &id)],
        DetailsArgs::Documents { on, ids } => by_ids(&on, &ids),
        DetailsArgs::Details { left, right, differences, .. } => {
            let ids = shown_ids(&differences);
            by_ids(&left, &ids.left).into_iter().chain(by_ids(&right, &ids.right)).collect()
        }
    };
    Ok(ReadStart::Request(ReadRequest::Engine { requests, failed_requests: None }))
}

/// The documents of replies by the key of their `_id`, in the order they first came; a document met again replaces
/// the first in its place, as a `Map` of JavaScript keeps it.
fn documents_by_key(replies: &[Reply]) -> JsonObject {
    let mut out = JsonObject::new();
    for reply in replies {
        if let Json::Array(documents) = reply.to_json() {
            for document in documents {
                out.insert(id_key(&id_of_document(&document)), document);
            }
        }
    }
    out
}

/// A document in mongosh syntax on one line, cut at 240 characters with `…`.
#[must_use]
pub fn preview_text(document: &Json) -> String {
    let characters: Vec<char> = formatted_value(document, Layout::OneLine, None).chars().collect();
    if characters.len() > LONGEST_PREVIEW {
        let mut cut: String = characters[..LONGEST_PREVIEW].iter().collect();
        cut.push('…');
        cut
    } else {
        characters.into_iter().collect()
    }
}

fn different_entries(
    ids: &[Json],
    left: &JsonObject,
    right: &JsonObject,
    options: &ComparisonOptions,
) -> Vec<DetailEntry> {
    let equality = equality_of(options);
    ids.iter()
        .filter_map(|id| {
            let key = id_key(id);
            let (left, right) = (left.get(&key)?, right.get(&key)?);
            let difference = field_diff(left, right, &equality);
            Some(DetailEntry::Different { id: id.clone(), rows: difference.rows, summary: difference.summary })
        })
        .collect()
}

fn one_side_entries(ids: &[Json], documents: &JsonObject, side: Side) -> Vec<DetailEntry> {
    ids.iter()
        .filter_map(|id| {
            let preview = preview_text(documents.get(&id_key(id))?);
            let id = id.clone();
            Some(match side {
                Side::Left => DetailEntry::OnlyLeft { id, preview },
                Side::Right => DetailEntry::OnlyRight { id, preview },
            })
        })
        .collect()
}

/// The entries of the list: different documents first, then those only on the left, then only on the right.
#[must_use]
pub fn detail_entries(replies: &[Reply], options: &ComparisonOptions, differences: &[Difference]) -> Vec<DetailEntry> {
    let ids = shown_ids(differences);
    let left_queries = ids.left.len().div_ceil(IDS_PER_QUERY).min(replies.len());
    let (lefts, rights) = replies.split_at(left_queries);
    let left = documents_by_key(lefts);
    let right = documents_by_key(rights);
    let mut entries = different_entries(&first_of(differences, DifferenceKind::Different), &left, &right, options);
    entries.extend(one_side_entries(&first_of(differences, DifferenceKind::OnlyLeft), &left, Side::Left));
    entries.extend(one_side_entries(&first_of(differences, DifferenceKind::OnlyRight), &right, Side::Right));
    entries
}

/// Feature: compare.read-details — for `details` the entries of the list (a difference whose document is gone from a
/// side is left out); for `selected` the document or *The document no longer exists.*; for `documents` the documents
/// found, in the order the server gave them.
///
/// # Errors
///
/// A failure when the arguments lack a side.
pub fn parse(replies: &[Reply], args: &Json) -> Decided<Json> {
    Ok(match details_args(args)? {
        DetailsArgs::Selected { .. } => {
            let selected = match replies.first().map(Reply::to_json) {
                Some(document @ Json::Object(_)) => SelectedDocument::Document { document },
                _ => SelectedDocument::Gone { message: text::inspector::GONE.to_owned() },
            };
            to_json(&selected)
        }
        DetailsArgs::Documents { .. } => {
            Json::Array(documents_by_key(replies).into_iter().map(|(_, each)| each).collect())
        }
        DetailsArgs::Details { options, differences, .. } => to_json(&detail_entries(replies, &options, &differences)),
    })
}

/// The feature, as the runner starts it.
pub const FEATURE: ReadFeature = ReadFeature { id: "compare.read-details", request, parse, after: None };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::compare::equality::tests::int;
    use crate::compare::page::inspector::{InspectorView, inspector_view};
    use crate::compare::read;
    use crate::compare::testing::{context_with, left_side, recorded, right_side};

    fn options() -> Json {
        json!({ "filter": "", "ignore": "", "ignoreOrder": true, "numbersByValue": true })
    }

    fn differences(kind: &str, count: i64, from: i64) -> Vec<Json> {
        (0..count).map(|index| json!({ "id": int(from + index), "kind": kind })).collect()
    }

    fn details_args_of(given: &[Json]) -> Json {
        json!({ "mode": "details", "left": left_side(), "right": right_side(), "options": options(), "differences": given })
    }

    fn sent(start: ReadStart) -> Json {
        let ReadStart::Request(ReadRequest::Engine { requests, .. }) = start else {
            return json!([]);
        };
        let sent: Vec<Json> = requests
            .iter()
            .map(|each| {
                let request = to_json(&each.request);
                let count = request["arguments"][0]["_id"]["$in"].as_array().map_or(0, Vec::len);
                json!([each.connection, count])
            })
            .collect();
        Json::Array(sent)
    }

    fn mongo_replies(replies: Json) -> Vec<Reply> {
        replies.as_array().unwrap().iter().cloned().map(Reply::Mongo).collect()
    }

    mod compare_read_details {
        use super::*;

        #[test]
        fn sends_one_find_of_15_ids_to_the_left_and_one_of_21_to_the_right() {
            let context = context_with("compare.read-details");
            let given: Vec<Json> =
                [differences("different", 12, 0), differences("only-left", 3, 100), differences("only-right", 9, 200)]
                    .concat();
            assert_eq!(
                sent(request(&context, &details_args_of(&given)).unwrap()),
                json!([["c-local", 15], ["c-prod", 21]])
            );
        }

        #[test]
        fn reads_300_of_1_204_different_documents_again_on_each_side_in_queries_of_500_or_fewer_ids() {
            let context = context_with("compare.read-details");
            let all = differences("different", 1204, 0);
            assert_eq!(
                sent(request(&context, &details_args_of(&all)).unwrap()),
                json!([["c-local", 300], ["c-prod", 300]])
            );
            let many = [differences("different", 300, 0), differences("only-left", 300, 1000)].concat();
            assert_eq!(
                sent(request(&context, &details_args_of(&many)).unwrap()),
                json!([["c-local", 500], ["c-local", 100], ["c-prod", 300]])
            );
        }

        #[test]
        fn says_what_differs_in_the_recorded_documents_of_mongodb_8_2() {
            let read_args = json!({ "left": left_side(), "right": right_side(), "options": options() });
            let result =
                read::parse(&[Reply::Mongo(recorded("find-left")), Reply::Mongo(recorded("find-right"))], &read_args)
                    .unwrap();
            let given = result["differences"].as_array().unwrap().clone();
            let entries = parse(&mongo_replies(recorded("details")), &details_args_of(&given)).unwrap();
            let shown: Vec<Json> = entries
                .as_array()
                .unwrap()
                .iter()
                .map(|entry| {
                    let what = if entry["kind"] == "different" { &entry["summary"] } else { &entry["preview"] };
                    json!([entry["kind"], entry["id"], what])
                })
                .collect();
            assert_eq!(
                Json::Array(shown),
                json!([
                    ["different", int(1), "status"],
                    ["different", int(5), "items.1.qty"],
                    ["only-left", int(4), "{ _id: 4, only: \"left\" }"],
                    ["only-left", int(6), "{ _id: 6, n: 1 }"],
                    ["only-right", int(7), "{ _id: 7, only: \"right\" }"],
                    ["only-right", { "$numberLong": "6" }, "{ _id: NumberLong(6), n: 1 }"],
                ])
            );
        }

        #[test]
        fn gives_the_row_field_order_to_a_document_whose_fields_differ_only_in_their_order() {
            let mut args = details_args_of(&differences("different", 1, 0));
            args["options"]["ignoreOrder"] = json!(false);
            let replies = mongo_replies(json!([
                [{ "_id": int(0), "a": int(1), "b": int(2) }],
                [{ "_id": int(0), "b": int(2), "a": int(1) }],
            ]));
            let entries = parse(&replies, &args).unwrap();
            assert_eq!(entries[0]["rows"], json!([{ "path": "(field order)" }]));
        }

        #[test]
        fn shows_240_characters_and_of_a_document_of_2_000_and_the_whole_of_it_in_the_inspector_island() {
            let document = json!({ "_id": int(1), "text": "x".repeat(2000) });
            let preview = preview_text(&document);
            assert_eq!(preview.encode_utf16().count(), 241);
            assert!(preview.ends_with('…'));
            let entry = DetailEntry::OnlyLeft { id: int(1), preview };
            let read = SelectedDocument::Document { document };
            let InspectorView::OneSide { document, missing, .. } = inspector_view(&entry, Some(&read.into())) else {
                panic!("not the inspector of one side");
            };
            assert!(document.unwrap().contains(&"x".repeat(2000)));
            assert_eq!(missing, "Missing on the right side");
        }

        #[test]
        fn leaves_out_a_different_document_deleted_on_the_right_since_the_comparison() {
            let replies = mongo_replies(json!([
                [{ "_id": int(0), "a": int(1) }, { "_id": int(1), "a": int(1) }],
                [{ "_id": int(1), "a": int(2) }],
            ]));
            let entries = parse(&replies, &details_args_of(&differences("different", 2, 0))).unwrap();
            let ids: Vec<Json> = entries.as_array().unwrap().iter().map(|entry| entry["id"].clone()).collect();
            assert_eq!(ids, vec![int(1)]);
        }

        #[test]
        fn reads_a_selected_row_with_findone_and_says_the_document_no_longer_exists_when_it_was_deleted() {
            let context = context_with("compare.read-details");
            let args =
                json!({ "mode": "selected", "left": left_side(), "right": right_side(), "side": "left", "id": int(4) });
            let ReadStart::Request(ReadRequest::Engine { requests, .. }) = request(&context, &args).unwrap() else {
                panic!("not an engine read");
            };
            assert_eq!(
                to_json(&requests[0].request),
                json!({
                    "engine": "mongodb",
                    "database": "shop",
                    "collection": "orders",
                    "method": "findOne",
                    "arguments": [{ "_id": int(4) }],
                })
            );
            assert_eq!(
                parse(&[Reply::Mongo(recorded("findOne"))], &args).unwrap(),
                json!({ "kind": "document", "document": { "_id": int(4), "only": "left" } })
            );
            assert_eq!(
                parse(&[Reply::Mongo(recorded("findOne-missing"))], &args).unwrap(),
                json!({ "kind": "gone", "message": "The document no longer exists." })
            );
        }

        #[test]
        fn reads_the_documents_of_a_side_by_id_500_a_query_for_the_writes() {
            let context = context_with("compare.read-details");
            let ids: Vec<Json> = (0..1200).map(int).collect();
            let args =
                json!({ "mode": "documents", "left": left_side(), "right": right_side(), "side": "right", "ids": ids });
            assert_eq!(
                sent(request(&context, &args).unwrap()),
                json!([["c-prod", 500], ["c-prod", 500], ["c-prod", 200]])
            );
        }
    }
}
