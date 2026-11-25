//! Ported from `src/features/aggregate/complete/vocabulary.ts`
//! The words suggested in a pipeline: stages, query, expression and accumulator operators, variables and the options of
//! Atlas Search, each with its note and the template of its value, in which `|` marks where the cursor lands. Ported
//! from Mongoster's `src/shared/complete.ts`.

/// A word: its name, its note, and the template of its value (`|` is the cursor).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Word {
    /// Its name.
    pub name: &'static str,
    /// Its note.
    pub note: &'static str,
    /// The template of its value.
    pub template: Option<&'static str>,
}

const fn word(name: &'static str, note: &'static str) -> Word {
    Word { name, note, template: None }
}

const fn with(name: &'static str, note: &'static str, template: &'static str) -> Word {
    Word { name, note, template: Some(template) }
}

const ONE: &str = "\"$|\"";

const INDEX_OPTION: Word = with("index", "search index (\"default\" when left out)", "\"|\"");

/// The operators of a filter that stand at its top level.
pub const QUERY_TOP: &[Word] = &[
    with("$and", "all conditions match", "[{ | }]"),
    with("$or", "at least one condition matches", "[{ | }]"),
    with("$nor", "no condition matches", "[{ | }]"),
    with("$expr", "aggregation expression", "{ | }"),
    with("$text", "text index search", "{ $search: \"|\" }"),
    with("$jsonSchema", "matches a JSON schema", "{ | }"),
    with("$where", "JavaScript condition", "\"|\""),
    with("$comment", "comment shown in logs", "\"|\""),
];

/// The operators of the condition of a field.
pub const QUERY_OPERATORS: &[Word] = &[
    word("$eq", "equal"),
    word("$ne", "not equal"),
    word("$gt", "greater than"),
    word("$gte", "greater or equal"),
    word("$lt", "less than"),
    word("$lte", "less or equal"),
    with("$in", "any of the values", "[|]"),
    with("$nin", "none of the values", "[|]"),
    with("$exists", "field present", "true|"),
    with("$type", "BSON type", "\"|\""),
    with("$regex", "regular expression", "/|/"),
    with("$options", "regex options", "\"i|\""),
    with("$elemMatch", "an array element matches", "{ | }"),
    word("$size", "array length"),
    with("$all", "array contains all", "[|]"),
    with("$not", "negates the conditions", "{ | }"),
    with("$mod", "divisor and remainder", "[|, 0]"),
];

/// The 28 stages, each with a skeleton.
pub const STAGE_WORDS: &[Word] = &[
    with("$match", "filter documents", "{ | }"),
    with("$project", "include, exclude or compute fields", "{ | }"),
    with("$addFields", "add computed fields", "{ | }"),
    with("$set", "add computed fields", "{ | }"),
    with("$unset", "remove fields", "\"|\""),
    with("$group", "group by a key", "{ _id: \"$|\" }"),
    with("$sort", "sort", "{ |: -1 }"),
    with("$limit", "first n documents", "|10"),
    with("$skip", "skip n documents", "|10"),
    with("$unwind", "one document per array element", "\"$|\""),
    with("$lookup", "join another collection", "{ from: \"|\", localField: \"\", foreignField: \"\", as: \"\" }"),
    with("$count", "count the documents", "\"|count\""),
    with("$sortByCount", "group, count and sort", "\"$|\""),
    with("$replaceRoot", "replace the document", "{ newRoot: \"$|\" }"),
    with("$replaceWith", "replace the document", "\"$|\""),
    with("$sample", "random documents", "{ size: |10 }"),
    with("$facet", "several pipelines at once", "{ |: [] }"),
    with("$bucket", "group into ranges", "{ groupBy: \"$|\", boundaries: [], default: \"other\" }"),
    with("$bucketAuto", "group into n ranges", "{ groupBy: \"$|\", buckets: 5 }"),
    with("$unionWith", "append another collection", "{ coll: \"|\" }"),
    with("$graphLookup", "recursive lookup", "{ | }"),
    with("$setWindowFields", "window functions", "{ | }"),
    with("$redact", "restrict content", "{ | }"),
    with("$search", "Atlas Search (first stage)", "{ index: \"|\", text: { query: \"\", path: \"\" } }"),
    with(
        "$searchMeta",
        "Atlas Search counts and facets (first stage)",
        "{ index: \"|\", exists: { path: \"\" }, count: { type: \"total\" } }",
    ),
    with(
        "$vectorSearch",
        "Vector Search (first stage)",
        "{ index: \"|\", path: \"\", queryVector: [], numCandidates: 100, limit: 10 }",
    ),
    with("$out", "write to a collection", "\"|\""),
    with("$merge", "merge into a collection", "{ into: \"|\" }"),
];

/// The accumulators of `$group` and of the `output` of `$bucket`.
pub const ACCUMULATORS: &[Word] = &[
    with("$sum", "sum (1 counts)", "|1"),
    with("$avg", "average", "\"$|\""),
    with("$min", "minimum", "\"$|\""),
    with("$max", "maximum", "\"$|\""),
    with("$first", "first value", "\"$|\""),
    with("$last", "last value", "\"$|\""),
    with("$push", "array of the values", "\"$|\""),
    with("$addToSet", "array of the distinct values", "\"$|\""),
    with("$count", "number of documents", "{}|"),
    with("$mergeObjects", "merged objects", "\"$|\""),
    with("$stdDevPop", "population standard deviation", "\"$|\""),
    with("$stdDevSamp", "sample standard deviation", "\"$|\""),
];

/// The expression operators, 68 of them.
pub const EXPRESSION_OPERATORS: &[Word] = &[
    word("$add", "sum"),
    word("$subtract", "difference"),
    word("$multiply", "product"),
    word("$divide", "quotient"),
    word("$mod", "remainder"),
    with("$abs", "absolute value", ONE),
    with("$round", "round", "[\"$|\", 0]"),
    with("$floor", "round down", ONE),
    with("$ceil", "round up", ONE),
    word("$eq", "equal"),
    word("$ne", "not equal"),
    word("$gt", "greater than"),
    word("$gte", "greater or equal"),
    word("$lt", "less than"),
    word("$lte", "less or equal"),
    word("$cmp", "compare (-1, 0, 1)"),
    word("$and", "all true"),
    word("$or", "any true"),
    word("$not", "negation"),
    with("$cond", "if / then / else", "{ if: |, then: , else:  }"),
    word("$ifNull", "first non-null value"),
    with("$switch", "first matching branch", "{ branches: [{ case: |, then:  }], default:  }"),
    word("$concat", "join strings"),
    with("$toLower", "lowercase", ONE),
    with("$toUpper", "uppercase", ONE),
    with("$trim", "trim whitespace", "{ input: \"$|\" }"),
    with("$split", "split a string", "[\"$|\", \",\"]"),
    with("$substrCP", "substring", "[\"$|\", 0, 1]"),
    with("$strLenCP", "string length", ONE),
    with("$regexMatch", "regex test", "{ input: \"$|\", regex: // }"),
    with("$replaceAll", "replace substrings", "{ input: \"$|\", find: \"\", replacement: \"\" }"),
    with("$size", "array length", ONE),
    with("$arrayElemAt", "element at an index", "[\"$|\", 0]"),
    with("$first", "first element", ONE),
    with("$last", "last element", ONE),
    with("$filter", "array elements matching", "{ input: \"$|\", as: \"item\", cond: {} }"),
    with("$map", "transform array elements", "{ input: \"$|\", as: \"item\", in: \"$$item\" }"),
    with("$reduce", "fold an array", "{ input: \"$|\", initialValue: 0, in: {} }"),
    word("$in", "value in array"),
    with("$slice", "part of an array", "[\"$|\", 5]"),
    word("$concatArrays", "join arrays"),
    with("$isArray", "is an array", ONE),
    with("$sortArray", "sorted array", "{ input: \"$|\", sortBy: 1 }"),
    with("$year", "year of a date", ONE),
    with("$month", "month of a date", ONE),
    with("$dayOfMonth", "day of a date", ONE),
    with("$hour", "hour of a date", ONE),
    with("$dateToString", "format a date", "{ format: \"%Y-%m-%d\", date: \"$|\" }"),
    with("$dateFromString", "parse a date", "{ dateString: \"$|\" }"),
    with("$dateTrunc", "truncate a date", "{ date: \"$|\", unit: \"day\" }"),
    with("$dateAdd", "add to a date", "{ startDate: \"$|\", unit: \"day\", amount: 1 }"),
    with("$dateDiff", "difference of dates", "{ startDate: \"$|\", endDate: \"$$NOW\", unit: \"day\" }"),
    with("$toString", "convert to string", ONE),
    with("$toInt", "convert to int", ONE),
    with("$toDouble", "convert to double", ONE),
    with("$toDate", "convert to date", ONE),
    with("$toObjectId", "convert to ObjectId", ONE),
    with("$type", "BSON type name", ONE),
    word("$mergeObjects", "merge objects"),
    with("$objectToArray", "object to k/v array", ONE),
    with("$arrayToObject", "k/v array to object", ONE),
    with("$getField", "field by name", "{ field: \"|\", input: \"$$ROOT\" }"),
    with("$literal", "value as is", "{ | }"),
    with("$meta", "search score, text score…", "\"searchScore|\""),
    word("$sum", "sum"),
    word("$avg", "average"),
    word("$min", "minimum"),
    word("$max", "maximum"),
];

/// The variables of an expression.
pub const VARIABLES: &[&str] = &["$$ROOT", "$$NOW", "$$CURRENT", "$$REMOVE"];

/// The names `$type` takes.
pub const BSON_TYPE_NAMES: &[&str] =
    &["string", "int", "double", "long", "decimal", "bool", "date", "objectId", "object", "array", "null", "number"];

/// The operators of `$search` and `$searchMeta`, also inside `compound` and `embeddedDocument`.
pub const SEARCH_OPERATORS: &[Word] = &[
    with("text", "full-text search", "{ query: \"|\", path: \"\" }"),
    with("compound", "combine operators", "{ must: [{ text: { query: \"|\", path: \"\" } }], should: [], filter: [] }"),
    with("autocomplete", "search as you type", "{ query: \"|\", path: \"\" }"),
    with("phrase", "words in this order", "{ query: \"|\", path: \"\" }"),
    with("equals", "equal value", "{ path: \"|\", value:  }"),
    with("range", "numbers or dates in a range", "{ path: \"|\", gte: , lte:  }"),
    with("in", "any of the values", "{ path: \"|\", value: [] }"),
    with("exists", "field present", "{ path: \"|\" }"),
    with("wildcard", "pattern with * and ?", "{ query: \"|\", path: \"\", allowAnalyzedField: true }"),
    with("regex", "regular expression", "{ query: \"|\", path: \"\", allowAnalyzedField: true }"),
    with("queryString", "Lucene query syntax", "{ defaultPath: \"|\", query: \"\" }"),
    with("near", "close to a number, date or point", "{ path: \"|\", origin: , pivot:  }"),
    with("moreLikeThis", "documents like these", "{ like: { | } }"),
    with("embeddedDocument", "inside arrays of documents", "{ path: \"|\", operator: {} }"),
];

/// The options of `$search`.
pub const SEARCH_OPTIONS: &[Word] = &[
    INDEX_OPTION,
    with("highlight", "matching passages ($meta: \"searchHighlights\")", "{ path: \"|\" }"),
    with("count", "number of matches ($$SEARCH_META)", "{ type: \"total|\" }"),
    with("sort", "sort by indexed fields", "{ |: -1 }"),
    with("returnStoredSource", "only the stored fields", "true|"),
    with("scoreDetails", "how the score is computed", "true|"),
    with("concurrent", "parallel search on search nodes", "true|"),
];

/// The options of `$searchMeta`.
pub const SEARCH_META_OPTIONS: &[Word] = &[
    INDEX_OPTION,
    with(
        "facet",
        "counts by value or range",
        "{ operator: { | }, facets: { byField: { type: \"string\", path: \"\" } } }",
    ),
    with("count", "number of matches", "{ type: \"total|\" }"),
];

/// The options of `$vectorSearch`.
pub const VECTOR_SEARCH_OPTIONS: &[Word] = &[
    with("index", "vector search index", "\"|\""),
    with("path", "field with the vectors", "\"|\""),
    with("queryVector", "the vector to compare", "[|]"),
    with("numCandidates", "nearest neighbors examined (10–20 × limit)", "|100"),
    with("limit", "documents returned", "|10"),
    with("filter", "pre-filter on the filter fields of the index", "{ | }"),
    with("exact", "exact search (ENN) instead of approximate", "true|"),
];

/// The values of `$meta`.
pub const META_VALUES: &[&str] = &[
    "\"searchScore\"",
    "\"vectorSearchScore\"",
    "\"searchHighlights\"",
    "\"searchScoreDetails\"",
    "\"textScore\"",
    "\"indexKey\"",
];

/// The scores a projection can add.
pub const META_ITEMS: &[(&str, &str)] = &[
    ("{ $meta: \"searchScore\" }", "score of $search"),
    ("{ $meta: \"vectorSearchScore\" }", "score of $vectorSearch"),
];
