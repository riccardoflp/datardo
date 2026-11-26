//! Ported from `src/features/table/match.ts`
//! Feature: table.match
//!
//! Whether a document of the page matches a filter, decided in the window as MongoDB decides it, for the colors of the
//! table only: nothing that writes may rely on it. Comparison, sets, `$exists`, `$type`, `$regex`, `$mod`, arrays and
//! logic; what needs the server is refused rather than approximated.

use super::matching::order::{Found, MISSING, Unreadable, array_found, compare_values, equal_values, numeric_of};
use super::matching::refusal::{FilterRefusal, refuse_filter};
use super::matching::regex::{is_regex_value, regex_matches, regex_of_value, regex_operand};
use super::matching::value_tests::{ValueTest, mod_test, size_operand, type_test};
use super::text::match_ as text;
use super::types::Document;
use crate::query::mongosh::ejson::{js_entries, subdocument, wrapper_type};
use datardo_shared::json::{Json, JsonObject};

/// What a test gives: whether it passes, or a value of a form the predicate does not expect.
type Passed = Result<bool, Unreadable>;

/// A test of a document, or of an element of an array inside `$elemMatch`.
type DocumentTest = Box<dyn Fn(&JsonObject) -> Passed + Send + Sync>;

/// A test of the values found at a path.
type ValuesTest = Box<dyn Fn(&[Found<'_>]) -> Passed + Send + Sync>;

/// What a part of a filter is made into, or the refusal of the filter.
type Made<T> = Result<T, FilterRefusal>;

/// A filter made into a predicate on documents (`table.match`).
pub struct Matcher {
    test: DocumentTest,
}

impl Matcher {
    /// Whether the document matches. A document the predicate cannot read does not match: drawing the table never
    /// stops for a rule.
    #[must_use]
    pub fn matches(&self, document: &Document) -> bool {
        (self.test)(document).unwrap_or(false)
    }
}

impl std::fmt::Debug for Matcher {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Matcher")
    }
}

/// The operators that need the server: refused rather than approximated.
const NEED_SERVER: [&str; 15] = [
    "$expr",
    "$where",
    "$text",
    "$jsonSchema",
    "$sampleRate",
    "$search",
    "$vectorSearch",
    "$geoWithin",
    "$geoIntersects",
    "$near",
    "$nearSphere",
    "$bitsAllSet",
    "$bitsAllClear",
    "$bitsAnySet",
    "$bitsAnyClear",
];

fn refuse_operator<T>(operator: &str) -> Made<T> {
    if NEED_SERVER.contains(&operator) {
        refuse_filter(&text::unsupported(operator))
    } else {
        refuse_filter(&text::unknown(operator))
    }
}

/// Whether a segment of a path is digits: an index of an array as well as a name.
fn index_of(segment: &str) -> Option<usize> {
    if !segment.is_empty() && segment.bytes().all(|byte| byte.is_ascii_digit()) {
        Some(segment.parse::<usize>().unwrap_or(usize::MAX))
    } else {
        None
    }
}

/// The values at a path: through sub-documents, into the elements of arrays (a numeric segment is also an index).
fn values_at<'a>(value: Found<'a>, path: &[String], at: usize, found: &mut Vec<Found<'a>>) {
    let Some(segment) = path.get(at) else {
        found.push(value);
        return;
    };
    if let Some(items) = array_found(value) {
        if let Some(element) = index_of(segment).and_then(|index| items.get(index)) {
            values_at(Some(element), path, at + 1, found);
        }
        for element in items.iter().filter(|each| subdocument(Some(each)).is_some()) {
            values_at(Some(element), path, at, found);
        }
    } else if let Some(field) = subdocument(value).and_then(|document| document.get(segment)) {
        values_at(Some(field), path, at + 1, found);
    } else {
        found.push(MISSING);
    }
}

/// The values at a path of a document.
fn values_of<'a>(document: &'a JsonObject, path: &[String]) -> Vec<Found<'a>> {
    let mut found = Vec::new();
    match path.first() {
        None => found.push(MISSING),
        Some(segment) => match document.get(segment).filter(|_| wrapper_type(document).is_none()) {
            Some(field) => values_at(Some(field), path, 1, &mut found),
            None => found.push(MISSING),
        },
    }
    found
}

/// Whether some value, or some element of an array among them, passes.
fn any_passes(test: &ValueTest, values: &[Found<'_>]) -> Passed {
    for value in values {
        if test(*value)? {
            return Ok(true);
        }
        if let Some(items) = array_found(*value) {
            for item in items {
                if test(Some(item))? {
                    return Ok(true);
                }
            }
        }
    }
    Ok(false)
}

/// A test true when a value at the path, or an element of an array there, passes.
fn any_value(test: ValueTest) -> ValuesTest {
    Box::new(move |values| any_passes(&test, values))
}

/// `{ $gt: 1 }`, as opposed to a sub-document to be equal to: its first key is an operator, and it is no DBRef.
fn operator_document(value: Option<&Json>) -> Option<&JsonObject> {
    let document = subdocument(value)?;
    if document.contains_key("$ref") && document.contains_key("$id") {
        return None;
    }
    js_entries(document).first().is_some_and(|(key, _)| key.starts_with('$')).then_some(document)
}

/// `{ field: value }`: equal, or a string the regular expression matches when the value is one.
fn equality_test(value: &Json) -> Made<ValueTest> {
    let wanted = value.clone();
    if is_regex_value(Some(value)) {
        let expression = regex_of_value(value, None)?;
        return Ok(Box::new(move |found| Ok(regex_matches(&expression, found) || equal_values(found, Some(&wanted))?)));
    }
    Ok(Box::new(move |found| equal_values(found, Some(&wanted))))
}

fn in_test(operator: &str, operand: &Json) -> Made<ValueTest> {
    let Json::Array(items) = operand else {
        return refuse_filter(&text::needs_array(operator));
    };
    let mut tests = Vec::with_capacity(items.len());
    for item in items {
        if operator_document(Some(item)).is_some() {
            return refuse_filter(&text::no_operator_in(operator));
        }
        tests.push(equality_test(item)?);
    }
    Ok(Box::new(move |found| {
        for test in &tests {
            if test(found)? {
                return Ok(true);
            }
        }
        Ok(false)
    }))
}

fn comparison(operator: &str, operand: &Json, accept: fn(i32) -> bool) -> Made<ValuesTest> {
    if is_regex_value(Some(operand)) {
        return refuse_filter(&text::compare_regex(operator));
    }
    let wanted = operand.clone();
    Ok(any_value(Box::new(move |found| Ok(compare_values(found, Some(&wanted))?.is_some_and(accept)))))
}

/// Whether an operand of `$exists` is false: `false`, `null` or a number that is 0.
fn is_false(operand: &Json) -> bool {
    if matches!(operand, Json::Bool(false) | Json::Null) {
        return true;
    }
    match numeric_of(Some(operand)) {
        Ok(Some(super::matching::order::Numeric::Whole(whole))) => whole == 0,
        Ok(Some(super::matching::order::Numeric::Double(double))) => double == 0.0,
        _ => false,
    }
}

fn all_test(operand: &Json) -> Made<ValuesTest> {
    let Json::Array(items) = operand else {
        return refuse_filter(&text::needs_array("$all"));
    };
    if items.is_empty() {
        return Ok(Box::new(|_| Ok(false)));
    }
    let mut parts = Vec::with_capacity(items.len());
    for item in items {
        let element_match = subdocument(Some(item))
            .filter(|document| js_entries(document).first().is_some_and(|(key, _)| *key == "$elemMatch"));
        parts.push(match element_match {
            Some(document) => elem_match_test(document.get("$elemMatch").unwrap_or(&Json::Null))?,
            None => any_value(equality_test(item)?),
        });
    }
    Ok(Box::new(move |values| {
        for part in &parts {
            if !part(values)? {
                return Ok(false);
            }
        }
        Ok(true)
    }))
}

fn elem_match_test(operand: &Json) -> Made<ValuesTest> {
    let Some(document) = subdocument(Some(operand)) else {
        return refuse_filter(text::ELEM_MATCH);
    };
    let logic = document.keys().any(|key| key == "$and" || key == "$or" || key == "$nor");
    // { $gte: 80, $lt: 85 } tests the elements' values; { sku: "A1", qty: { $gt: 1 } } the elements as documents.
    if !document.is_empty() && document.keys().all(|key| key.starts_with('$')) && !logic {
        let test = operators_test(document)?;
        return Ok(Box::new(move |values| {
            for items in values.iter().filter_map(|value| array_found(*value)) {
                for element in items {
                    if test(&[Some(element)])? {
                        return Ok(true);
                    }
                }
            }
            Ok(false)
        }));
    }
    let test = document_test(document)?;
    Ok(Box::new(move |values| {
        for items in values.iter().filter_map(|value| array_found(*value)) {
            for element in items.iter().filter_map(|element| subdocument(Some(element))) {
                if test(element)? {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }))
}

fn not_test(operand: &Json) -> Made<ValuesTest> {
    if is_regex_value(Some(operand)) {
        let inner = any_value(equality_test(operand)?);
        return Ok(negation(inner));
    }
    let Some(operators) = operator_document(Some(operand)) else {
        return refuse_filter(text::NOT);
    };
    Ok(negation(operators_test(operators)?))
}

fn negation(test: ValuesTest) -> ValuesTest {
    Box::new(move |values| Ok(!test(values)?))
}

fn comparison_operator(operator: &str, operand: &Json) -> Made<Option<ValuesTest>> {
    let equal = |operand: &Json| -> ValueTest {
        let wanted = operand.clone();
        Box::new(move |found| equal_values(found, Some(&wanted)))
    };
    Ok(Some(match operator {
        "$eq" => any_value(equal(operand)),
        "$ne" => negation(any_value(equal(operand))),
        "$gt" => comparison(operator, operand, |difference| difference > 0)?,
        "$gte" => comparison(operator, operand, |difference| difference >= 0)?,
        "$lt" => comparison(operator, operand, |difference| difference < 0)?,
        "$lte" => comparison(operator, operand, |difference| difference <= 0)?,
        "$in" => any_value(in_test(operator, operand)?),
        "$nin" => negation(any_value(in_test(operator, operand)?)),
        _ => return Ok(None),
    }))
}

fn operator_test(operator: &str, operand: &Json, operators: &JsonObject) -> Made<ValuesTest> {
    if let Some(compared) = comparison_operator(operator, operand)? {
        return Ok(compared);
    }
    match operator {
        "$exists" => {
            if is_false(operand) {
                Ok(Box::new(|values| Ok(values.iter().all(Option::is_none))))
            } else {
                Ok(Box::new(|values| Ok(values.iter().any(Option::is_some))))
            }
        }
        "$type" => Ok(any_value(type_test(operand)?)),
        "$regex" => {
            let expression = regex_operand(operand, operators.get("$options"))?;
            Ok(any_value(Box::new(move |found| Ok(regex_matches(&expression, found)))))
        }
        "$mod" => Ok(any_value(mod_test(operand)?)),
        "$size" => {
            let size = size_operand(operand)?;
            Ok(Box::new(move |values| {
                Ok(values.iter().any(|value| array_found(*value).is_some_and(|items| items.len() == size)))
            }))
        }
        "$all" => all_test(operand),
        "$elemMatch" => elem_match_test(operand),
        "$not" => not_test(operand),
        "$and" | "$or" | "$nor" => refuse_filter(&text::logic_on_field(operator)),
        _ => refuse_operator(operator),
    }
}

fn operators_test(operators: &JsonObject) -> Made<ValuesTest> {
    let mut tests = Vec::new();
    for (operator, operand) in js_entries(operators) {
        if operator == "$options" {
            if !operators.contains_key("$regex") {
                return refuse_filter(text::OPTIONS_WITHOUT_REGEX);
            }
        } else if operator.starts_with('$') {
            tests.push(operator_test(operator, operand, operators)?);
        } else {
            return refuse_operator(operator);
        }
    }
    Ok(Box::new(move |values| {
        for test in &tests {
            if !test(values)? {
                return Ok(false);
            }
        }
        Ok(true)
    }))
}

fn field_test(path: Vec<String>, condition: &Json) -> Made<DocumentTest> {
    let test = match operator_document(Some(condition)) {
        Some(operators) => operators_test(operators)?,
        None => any_value(equality_test(condition)?),
    };
    Ok(Box::new(move |document| test(&values_of(document, &path))))
}

fn logic_test(operator: &str, operand: &Json) -> Made<DocumentTest> {
    let items = match operand {
        Json::Array(items) if !items.is_empty() => items,
        _ => return refuse_filter(&text::logic(operator)),
    };
    let mut parts = Vec::with_capacity(items.len());
    for part in items {
        match subdocument(Some(part)) {
            Some(document) => parts.push(document_test(document)?),
            None => return refuse_filter(&text::logic_documents(operator)),
        }
    }
    let every = operator == "$and";
    let negated = operator == "$nor";
    Ok(Box::new(move |document| {
        for part in &parts {
            let passed = part(document)?;
            if every && !passed {
                return Ok(false);
            }
            if !every && passed {
                return Ok(!negated);
            }
        }
        Ok(every || negated)
    }))
}

fn top_operator_test(operator: &str, operand: &Json) -> Made<Option<DocumentTest>> {
    match operator {
        "$and" | "$or" | "$nor" => logic_test(operator, operand).map(Some),
        "$comment" => Ok(None),
        _ => refuse_operator(operator),
    }
}

/// The fields of a document joined by an and, with the logic operators at its top.
fn document_test(filter: &JsonObject) -> Made<DocumentTest> {
    let mut parts = Vec::new();
    for (key, value) in js_entries(filter) {
        let part = if key.starts_with('$') {
            top_operator_test(key, value)?
        } else {
            Some(field_test(key.split('.').map(str::to_owned).collect(), value)?)
        };
        parts.extend(part);
    }
    Ok(Box::new(move |document| {
        for part in &parts {
            if !part(document)? {
                return Ok(false);
            }
        }
        Ok(true)
    }))
}

/// Feature: table.match
///
/// A filter as `query.parse` reads it, made once into a predicate on the documents of the page, or refused with the
/// message the user reads under the condition. A document the predicate cannot read does not match.
///
/// # Errors
/// The refusal of the filter, with the message the user reads.
pub fn matcher_of_filter(filter: &Json) -> Result<Matcher, FilterRefusal> {
    let Some(document) = subdocument(Some(filter)) else {
        return refuse_filter(text::NOT_DOCUMENT);
    };
    Ok(Matcher { test: document_test(document)? })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod table_match {
        use super::super::*;
        use crate::table::testing::{people, value};

        /// Whether the filter, written in mongosh syntax, matches the document, written the same way.
        fn matches(filter: &str, document: &str) -> bool {
            matches_document(filter, value(document).as_object().unwrap())
        }

        fn matches_document(filter: &str, document: &Document) -> bool {
            match matcher_of_filter(&value(filter)) {
                Ok(matcher) => matcher.matches(document),
                Err(refusal) => panic!("{}", refusal.message),
            }
        }

        /// The message a refused filter gives.
        fn refusal(filter: &str) -> Option<String> {
            matcher_of_filter(&value(filter)).err().map(|refusal| refusal.message)
        }

        #[test]
        fn gives_the_answer_of_each_worked_example() {
            let examples = [
                ("{ amount: { $gt: 5 } }", "{ amount: \"10\" }", false),
                ("{ n: 5 }", "{ n: NumberDecimal(\"5.0\") }", true),
                ("{ n: { $type: \"long\" } }", "{ n: 5 }", false),
                ("{ n: NumberLong(\"9007199254740993\") }", "{ n: NumberLong(\"9007199254740992\") }", false),
                ("{ \"items.sku\": \"b\" }", "{ items: [ { sku: \"a\" }, { sku: \"b\" } ] }", true),
                ("{ deletedAt: null }", "{ a: 1 }", true),
                ("{ deletedAt: { $exists: true } }", "{ deletedAt: null }", true),
                ("{ status: { $ne: \"ok\" } }", "{ other: 1 }", true),
                ("{ scores: { $elemMatch: { $gt: 80, $lt: 85 } } }", "{ scores: [70, 95] }", false),
                ("{ scores: { $gt: 80, $lt: 85 } }", "{ scores: [70, 95] }", true),
            ];
            for (filter, document, expected) in examples {
                assert_eq!(matches(filter, document), expected, "{filter} on {document}");
            }
        }

        #[test]
        fn matches_amount_gt_1000_on_1500_not_on_1000_nor_on_2000() {
            assert!(matches("{ amount: { $gt: 1000 } }", "{ amount: 1500 }"));
            assert!(!matches("{ amount: { $gt: 1000 } }", "{ amount: 1000 }"));
            assert!(!matches("{ amount: { $gt: 1000 } }", "{ amount: \"2000\" }"));
        }

        #[test]
        fn matches_an_element_of_an_array_and_ne_is_its_negation() {
            assert!(matches("{ tags: \"red\" }", "{ tags: [\"blue\", \"red\"] }"));
            assert!(!matches("{ tags: { $ne: \"red\" } }", "{ tags: [\"blue\", \"red\"] }"));
        }

        #[test]
        fn matches_type_by_the_exact_type_and_number_any_of_the_four() {
            let numbers = ["5", "NumberLong(5)", "Double(5)", "NumberDecimal(\"5\")"];
            let found: Vec<bool> = numbers
                .iter()
                .map(|number| matches("{ n: { $type: \"number\" } }", &format!("{{ n: {number} }}")))
                .collect();
            assert_eq!(found, [true, true, true, true]);
            let found: Vec<bool> = numbers
                .iter()
                .map(|number| matches("{ n: { $type: \"double\" } }", &format!("{{ n: {number} }}")))
                .collect();
            assert_eq!(found, [false, false, true, false]);
            assert!(matches("{ n: { $type: 18 } }", "{ n: NumberLong(5) }"));
            assert!(matches("{ n: { $type: [\"string\", \"int\"] } }", "{ n: 5 }"));
        }

        #[test]
        fn matches_a_regular_expression_as_a_value_and_as_regex_with_options() {
            assert!(matches("{ name: /^a/i }", "{ name: \"Ada\" }"));
            assert!(matches("{ name: { $regex: \"^a\", $options: \"i\" } }", "{ name: \"Ada\" }"));
            assert!(!matches("{ name: { $regex: \"^a\" } }", "{ name: \"Ada\" }"));
            assert!(matches("{ name: { $regex: \"a d a\", $options: \"ix\" } }", "{ name: \"Ada\" }"));
            assert!(matches("{ name: { $in: [/^b/, \"Ada\"] } }", "{ name: \"Ada\" }"));
        }

        #[test]
        fn compares_strings_by_code_point() {
            assert!(matches("{ s: { $gt: \"\u{fffd}\" } }", "{ s: \"😀\" }"));
            assert!(!matches("{ s: { $lt: \"\u{fffd}\" } }", "{ s: \"😀\" }"));
        }

        #[test]
        fn matches_elem_match_with_a_sub_filter_on_ada_of_the_three_people() {
            let a1: Vec<bool> = people()
                .iter()
                .map(|person| matches_document("{ items: { $elemMatch: { sku: \"A1\", qty: { $gt: 1 } } } }", person))
                .collect();
            let b2: Vec<bool> = people()
                .iter()
                .map(|person| matches_document("{ items: { $elemMatch: { sku: \"B2\", qty: { $gt: 1 } } } }", person))
                .collect();
            assert_eq!(a1, [true, false, false]);
            assert_eq!(b2, [false, false, false]);
        }

        #[test]
        fn refuses_what_needs_the_server_unknown_operators_and_operands_mongodb_refuses() {
            let refused = |filter: &str| refusal(filter).unwrap_or_default();
            assert_eq!(refused("{ $expr: { $gt: [\"$a\", \"$b\"] } }"), "$expr is not supported in a formatting rule.");
            assert_eq!(refused("{ a: { $foo: 1 } }"), "Unknown operator $foo.");
            assert_eq!(refused("{ a: { $mod: [0, 1] } }"), "$mod: the divisor can not be 0.");
            assert_eq!(refused("{ a: { $where: 1 } }"), "$where is not supported in a formatting rule.");
            assert_eq!(refused("{ a: { $near: [0, 0] } }"), "$near is not supported in a formatting rule.");
            assert_eq!(refused("[1]"), "The condition must be a document: { field: value }.");
            assert_eq!(refused("{ a: { $in: 1 } }"), "$in needs an array.");
            assert_eq!(refused("{ a: { $all: 1 } }"), "$all needs an array.");
            assert_eq!(refused("{ a: { $size: 1.5 } }"), "$size needs a whole number.");
            assert_eq!(refused("{ a: { $mod: [1] } }"), "$mod needs an array of two numbers: [ divisor, remainder ].");
            assert_eq!(refused("{ a: { $type: \"text\" } }"), "$type: unknown type \"text\".");
            assert_eq!(refused("{ a: { $options: \"i\" } }"), "$options needs $regex.");
            assert_eq!(refused("{ a: { $elemMatch: 1 } }"), "$elemMatch needs a document.");
            assert_eq!(
                refused("{ a: { $not: 1 } }"),
                "$not needs an operator such as { $gt: 1 } or a regular expression."
            );
            assert_eq!(refused("{ $and: [] }"), "$and needs a non-empty array of conditions.");
            assert_eq!(refused("{ a: { $gt: /x/ } }"), "$gt can't compare with a regular expression.");
            assert_eq!(
                refused("{ a: { $or: [{ b: 1 }] } }"),
                "$or goes at the top of the condition or inside $elemMatch, not on a field."
            );
            assert!(refused("{ a: { $regex: \"(\" } }").starts_with("Invalid regular expression /(/: "));
        }

        #[test]
        fn compares_numbers_exactly_across_int32_int64_and_double_and_a_decimal128_as_a_javascript_number() {
            assert!(matches("{ n: 5 }", "{ n: NumberLong(5) }"));
            assert!(matches("{ n: 5 }", "{ n: Double(5) }"));
            assert!(!matches("{ n: NumberLong(\"9007199254740993\") }", "{ n: 9007199254740992.0 }"));
            assert!(matches("{ n: { $gt: 9007199254740992.0 } }", "{ n: NumberLong(\"9007199254740993\") }"));
            assert!(matches("{ n: { $gt: 2.5 } }", "{ n: 3 }"));
            assert!(matches("{ n: { $lt: 2.5 } }", "{ n: 2 }"));
            assert!(!matches("{ n: { $lt: NaN } }", "{ n: 1 }"));
            assert!(matches("{ n: { $gt: NaN } }", "{ n: 1 }"));
        }

        #[test]
        fn follows_paths_into_sub_documents_arrays_and_indexes() {
            let people = people();
            assert!(matches_document("{ \"address.city\": \"Milano\" }", &people[0]));
            assert!(matches_document("{ \"items.1.qty\": 1 }", &people[0]));
            assert!(!matches_document("{ \"items.0.qty\": 1 }", &people[0]));
            assert!(matches_document("{ \"address.city\": null }", &people[1]));
        }

        #[test]
        fn compares_sub_documents_field_by_field_in_their_order_and_arrays_whole_or_by_element() {
            assert!(matches("{ a: { b: 1, c: 2 } }", "{ a: { b: NumberLong(1), c: 2.0 } }"));
            assert!(!matches("{ a: { c: 2, b: 1 } }", "{ a: { b: 1, c: 2 } }"));
            assert!(matches("{ a: [1, 2] }", "{ a: [1, 2] }"));
            assert!(matches("{ a: [1, 2] }", "{ a: [[1, 2], 3] }"));
            assert!(matches("{ a: { $size: 2 } }", "{ a: [1, 2] }"));
        }

        #[test]
        fn matches_in_nin_all_exists_mod_not_and_the_logic_operators() {
            assert!(matches("{ a: { $in: [1, 2] } }", "{ a: 2 }"));
            assert!(!matches("{ a: { $nin: [1, 2] } }", "{ a: 2 }"));
            assert!(matches("{ a: { $all: [1, 2] } }", "{ a: [2, 3, 1] }"));
            assert!(!matches("{ a: { $all: [] } }", "{ a: [] }"));
            assert!(matches("{ a: { $exists: false } }", "{ b: 1 }"));
            assert!(matches("{ a: { $mod: [4, 1] } }", "{ a: 5.9 }"));
            assert!(matches("{ a: { $mod: [4, -1] } }", "{ a: -5 }"));
            assert!(matches("{ a: { $not: { $gt: 2 } } }", "{ a: 1 }"));
            assert!(!matches("{ a: { $not: /^x/ } }", "{ a: \"xy\" }"));
            assert!(matches("{ $or: [{ a: 1 }, { b: 1 }], $comment: \"x\" }", "{ b: 1 }"));
            assert!(!matches("{ $nor: [{ a: 1 }] }", "{ a: 1 }"));
            assert!(matches("{ a: { $elemMatch: { $or: [{ b: 1 }, { c: 1 }] } } }", "{ a: [{ c: 1 }] }"));
        }

        #[test]
        fn compares_dates_object_ids_booleans_and_timestamps_within_their_own_type() {
            assert!(matches("{ d: { $gte: ISODate(\"2024-01-01\") } }", "{ d: ISODate(\"2024-06-01\") }"));
            assert!(!matches("{ d: { $gte: ISODate(\"2024-01-01\") } }", "{ d: \"2025\" }"));
            assert!(matches("{ _id: { $lt: ObjectId(\"ffffffffffffffffffffffff\") } }", "{ _id: ObjectId() }"));
            assert!(matches("{ b: { $gt: false } }", "{ b: true }"));
            assert!(matches("{ t: { $gt: Timestamp(1, 2) } }", "{ t: Timestamp(1, 3) }"));
            assert!(matches(
                "{ u: UUID(\"0f8fad5b-d9cb-469f-a165-70867728950e\") }",
                "{ u: UUID(\"0f8fad5bd9cb469fa16570867728950e\") }"
            ));
        }

        #[test]
        fn does_not_match_a_document_of_a_form_it_does_not_expect() {
            let odd = serde_json::json!({ "n": { "$numberLong": "twelve" } });
            let matcher = matcher_of_filter(&value("{ n: { $gt: 1 } }")).unwrap();
            assert!(!matcher.matches(odd.as_object().unwrap()));
        }
    }
}
