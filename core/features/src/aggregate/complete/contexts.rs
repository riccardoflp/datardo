//! Ported from `src/features/aggregate/complete/contexts.ts`
//! What a value, or the keys of an object, can be at some place of a pipeline: the context of the cursor, found by
//! going down from the stage (or from the whole pipeline) through the keys of the objects that hold it. Ported from
//! Mongoster's `src/shared/complete.ts` (`stageContext`, `child`, `searchChild`).

use super::vocabulary::{
    BSON_TYPE_NAMES, META_VALUES, SEARCH_META_OPTIONS, SEARCH_OPTIONS, VECTOR_SEARCH_OPTIONS, Word,
};
use crate::monitor::parts::ejson::json_text;
use datardo_shared::json::Json;

/// A context of the cursor.
#[derive(Clone, PartialEq, Debug)]
pub enum Place {
    /// A filter; `element` the array whose elements it matches (`$elemMatch`).
    Query {
        /// The path its keys are under.
        prefix: String,
        /// The array of an `$elemMatch`.
        element: Option<String>,
    },
    /// The condition of a field.
    Field {
        /// The field.
        field: String,
    },
    /// A value of a field.
    Value {
        /// The field.
        field: String,
    },
    /// A list of values of a context.
    List {
        /// The context of its elements.
        of: Box<Place>,
    },
    /// One of some values, as they are written.
    Enum {
        /// The values.
        values: Vec<String>,
    },
    /// A sort.
    Sort,
    /// A projection.
    Project,
    /// An expression; `include` in a projection, where `1` and `0` are values too.
    Expression {
        /// Whether it is in a projection.
        include: bool,
    },
    /// A pipeline.
    Pipeline,
    /// A stage.
    Stage,
    /// The body of `$group`.
    Group,
    /// The accumulators of an output.
    Accumulators,
    /// Outputs named by the user, each of a context.
    Outputs {
        /// The context of each output.
        of: Box<Place>,
    },
    /// An options object: `keys` its keys, `words` its keys with their notes; `value` what it can be instead of an
    /// object.
    Options {
        /// Its keys.
        keys: Vec<&'static str>,
        /// The context of the value of each key.
        children: Vec<(&'static str, Place)>,
        /// What it can be instead of an object.
        value: Option<Box<Place>>,
        /// Its keys with their notes.
        words: Option<&'static [Word]>,
    },
    /// A field name; `vector`: the arrays of numbers first.
    FieldName {
        /// Whether the arrays of numbers come first.
        vector: bool,
    },
    /// The operators of `$search`, with the options of the stage when `stage` is set.
    Search {
        /// The stage.
        stage: Option<&'static str>,
    },
    /// The names of the collection's search indexes of a type.
    SearchIndex {
        /// The type.
        type_: &'static str,
    },
    /// Nothing.
    None,
}

const NONE: Place = Place::None;
const EXPRESSION: Place = Place::Expression { include: false };
const PATH: Place = Place::FieldName { vector: false };

fn bool_place() -> Place {
    Place::Enum { values: vec!["true".to_owned(), "false".to_owned()] }
}

fn options(children: Vec<(&'static str, Place)>, value: Option<Place>) -> Place {
    let keys = children.iter().map(|(key, _)| *key).collect();
    Place::Options { keys, children, value: value.map(Box::new), words: None }
}

fn described(words: &'static [Word], children: Vec<(&'static str, Place)>) -> Place {
    Place::Options { keys: words.iter().map(|word| word.name).collect(), children, value: None, words: Some(words) }
}

fn one_of(values: &[&str]) -> Place {
    Place::Enum { values: values.iter().map(|value| json_text(&Json::from(*value))).collect() }
}

/// What an option of `$search` or `$searchMeta` can be.
fn search_option(key: &str) -> Option<Place> {
    match key {
        "index" => Some(Place::SearchIndex { type_: "search" }),
        "highlight" => Some(options(vec![("path", PATH), ("maxCharsToExamine", NONE), ("maxNumPassages", NONE)], None)),
        "count" => Some(options(vec![("type", one_of(&["total", "lowerBound"])), ("threshold", NONE)], None)),
        "sort" => Some(Place::Sort),
        "returnStoredSource" | "scoreDetails" | "concurrent" => Some(bool_place()),
        "facet" => {
            let facet = options(
                vec![
                    ("type", one_of(&["string", "number", "date"])),
                    ("path", PATH),
                    ("numBuckets", NONE),
                    ("boundaries", NONE),
                    ("default", NONE),
                ],
                None,
            );
            Some(options(
                vec![("operator", Place::Search { stage: None }), ("facets", Place::Outputs { of: Box::new(facet) })],
                None,
            ))
        }
        _ => None,
    }
}

fn score() -> Place {
    options(
        vec![
            ("boost", options(vec![("value", NONE), ("path", PATH)], None)),
            ("constant", options(vec![("value", NONE)], None)),
        ],
        None,
    )
}

fn fuzzy() -> Place {
    options(vec![("maxEdits", NONE), ("prefixLength", NONE), ("maxExpansions", NONE)], None)
}

fn operators() -> Place {
    Place::List { of: Box::new(Place::Search { stage: None }) }
}

/// The children of an options object, with `path` and `score` (`...common`) where the TypeScript spreads them.
fn with_common(before: Vec<(&'static str, Place)>, after: Vec<(&'static str, Place)>) -> Vec<(&'static str, Place)> {
    let mut children = before;
    children.push(("path", PATH));
    children.push(("score", score()));
    children.extend(after);
    children
}

/// What the value of a `$search` operator is.
fn search_operator_place(key: &str) -> Option<Place> {
    let place = match key {
        "text" => with_common(
            vec![("query", NONE)],
            vec![("fuzzy", fuzzy()), ("matchCriteria", one_of(&["any", "all"])), ("synonyms", NONE)],
        ),
        "phrase" => with_common(vec![("query", NONE)], vec![("slop", NONE), ("synonyms", NONE)]),
        "autocomplete" => {
            with_common(vec![("query", NONE)], vec![("tokenOrder", one_of(&["any", "sequential"])), ("fuzzy", fuzzy())])
        }
        "compound" => vec![
            ("must", operators()),
            ("should", operators()),
            ("filter", operators()),
            ("mustNot", operators()),
            ("minimumShouldMatch", NONE),
            ("score", score()),
        ],
        "equals" | "in" => with_common(vec![], vec![("value", NONE)]),
        "range" => with_common(vec![], vec![("gt", NONE), ("gte", NONE), ("lt", NONE), ("lte", NONE)]),
        "exists" => with_common(vec![], vec![]),
        "wildcard" | "regex" => with_common(vec![("query", NONE)], vec![("allowAnalyzedField", bool_place())]),
        "queryString" => vec![("defaultPath", PATH), ("query", NONE), ("score", score())],
        "near" => with_common(vec![], vec![("origin", NONE), ("pivot", NONE)]),
        "moreLikeThis" => vec![("like", NONE), ("score", score())],
        "embeddedDocument" => vec![("path", PATH), ("operator", Place::Search { stage: None }), ("score", score())],
        _ => return None,
    };
    Some(options(place, None))
}

/// What the value of a `$search` operator, or with `stage` of an option of the stage, can be.
fn search_child(key: &str, stage: Option<&str>) -> Place {
    let option = stage.and_then(|_| search_option(key));
    option.or_else(|| search_operator_place(key)).unwrap_or(NONE)
}

/// What the body of a stage is: `$limit`, `$skip`, `$count` and `$out` suggest nothing; an unknown stage, expressions.
#[must_use]
pub fn stage_place(name: &str) -> Place {
    let outputs = |of: Place| Place::Outputs { of: Box::new(of) };
    match name {
        "$match" => Place::Query { prefix: String::new(), element: None },
        "$sort" => Place::Sort,
        "$project" | "$addFields" | "$set" => Place::Project,
        "$group" => Place::Group,
        "$unwind" => options(
            vec![("path", EXPRESSION), ("includeArrayIndex", NONE), ("preserveNullAndEmptyArrays", bool_place())],
            Some(EXPRESSION),
        ),
        "$lookup" => options(
            vec![
                ("from", NONE),
                ("localField", PATH),
                ("foreignField", NONE),
                ("as", NONE),
                ("let", outputs(EXPRESSION)),
                ("pipeline", Place::Pipeline),
            ],
            None,
        ),
        "$unset" => PATH,
        "$replaceRoot" => options(vec![("newRoot", EXPRESSION)], None),
        "$sample" => options(vec![("size", NONE)], None),
        "$facet" => outputs(Place::Pipeline),
        "$bucket" => options(
            vec![
                ("groupBy", EXPRESSION),
                ("boundaries", NONE),
                ("default", NONE),
                ("output", outputs(Place::Accumulators)),
            ],
            None,
        ),
        "$bucketAuto" => options(
            vec![
                ("groupBy", EXPRESSION),
                ("buckets", NONE),
                ("output", outputs(Place::Accumulators)),
                ("granularity", NONE),
            ],
            None,
        ),
        "$unionWith" => options(vec![("coll", NONE), ("pipeline", Place::Pipeline)], None),
        "$merge" => options(
            vec![
                ("into", NONE),
                ("on", NONE),
                ("whenMatched", one_of(&["replace", "keepExisting", "merge", "fail"])),
                ("whenNotMatched", one_of(&["insert", "discard", "fail"])),
            ],
            None,
        ),
        "$search" => Place::Search { stage: Some("$search") },
        "$searchMeta" => Place::Search { stage: Some("$searchMeta") },
        "$vectorSearch" => described(
            VECTOR_SEARCH_OPTIONS,
            vec![
                ("index", Place::SearchIndex { type_: "vectorSearch" }),
                ("path", Place::FieldName { vector: true }),
                ("filter", Place::Query { prefix: String::new(), element: None }),
                ("exact", bool_place()),
            ],
        ),
        "$limit" | "$skip" | "$count" | "$out" => NONE,
        _ => EXPRESSION,
    }
}

/// The options of `$search` or `$searchMeta`.
#[must_use]
pub fn search_stage_options(stage: &str) -> &'static [Word] {
    if stage == "$searchMeta" { SEARCH_META_OPTIONS } else { SEARCH_OPTIONS }
}

const COMPARISONS: &[&str] = &["$eq", "$ne", "$gt", "$gte", "$lt", "$lte"];

fn query_child(prefix: &str, element: Option<&str>, key: Option<&str>) -> Place {
    let Some(key) = key else {
        return NONE;
    };
    match key {
        "$and" | "$or" | "$nor" => {
            Place::List { of: Box::new(Place::Query { prefix: prefix.to_owned(), element: None }) }
        }
        "$expr" => EXPRESSION,
        "$text" => options(
            vec![
                ("$search", NONE),
                ("$language", NONE),
                ("$caseSensitive", bool_place()),
                ("$diacriticSensitive", bool_place()),
            ],
            None,
        ),
        _ if key.starts_with('$') => element.map_or(NONE, |element| field_child(element, Some(key))),
        _ => Place::Field { field: format!("{prefix}{key}") },
    }
}

fn field_child(field: &str, key: Option<&str>) -> Place {
    let Some(key) = key.filter(|key| key.starts_with('$')) else {
        return NONE;
    };
    match key {
        "$in" | "$nin" | "$all" => Place::List { of: Box::new(Place::Value { field: field.to_owned() }) },
        "$elemMatch" => Place::Query { prefix: format!("{field}."), element: Some(field.to_owned()) },
        "$not" => Place::Field { field: field.to_owned() },
        "$exists" => bool_place(),
        "$type" => one_of(BSON_TYPE_NAMES),
        _ if COMPARISONS.contains(&key) => Place::Value { field: field.to_owned() },
        _ => NONE,
    }
}

fn keyed_child(place: &Place, key: &str) -> Place {
    match place {
        Place::Sort => Place::Enum { values: vec!["1".to_owned(), "-1".to_owned()] },
        Place::Project => Place::Expression { include: true },
        Place::Stage => stage_place(key),
        Place::Group => {
            if key == "_id" {
                EXPRESSION
            } else {
                Place::Accumulators
            }
        }
        Place::Accumulators => EXPRESSION,
        Place::Outputs { of } => (**of).clone(),
        Place::Options { children, .. } => {
            children.iter().find(|(each, _)| *each == key).map_or(NONE, |(_, child)| child.clone())
        }
        Place::Search { stage } => search_child(key, *stage),
        _ => NONE,
    }
}

/// The context of the value under `key` (`None`: an element of an array) of a value in the context `place`.
#[must_use]
pub fn child(place: &Place, key: Option<&str>) -> Place {
    match place {
        Place::Query { prefix, element } => query_child(prefix, element.as_deref(), key),
        Place::Field { field } => field_child(field, key),
        Place::List { of } => {
            if key.is_none() {
                (**of).clone()
            } else {
                NONE
            }
        }
        Place::Expression { .. } => {
            if key == Some("$meta") {
                Place::Enum { values: META_VALUES.iter().map(|value| (*value).to_owned()).collect() }
            } else {
                EXPRESSION
            }
        }
        Place::Pipeline => {
            if key.is_none() {
                Place::Stage
            } else {
                NONE
            }
        }
        Place::FieldName { .. } => {
            if key.is_none() {
                place.clone()
            } else {
                NONE
            }
        }
        _ => key.map_or(NONE, |key| keyed_child(place, key)),
    }
}
