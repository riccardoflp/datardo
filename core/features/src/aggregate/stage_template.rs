//! Ported from `src/features/aggregate/stage-template.ts`
//! Feature: aggregate.stage-template
//!
//! The starting body of a stage, by its name, so that a stage starts from something that already parses; and the body
//! a stage keeps or takes when its name changes. A body on several lines is indented by two spaces.

use datardo_shared::text_units::js_trim;

/// The templates, in the order of the suggestions of a stage name: `$match` first and `$merge` last.
pub const STAGE_TEMPLATES: &[(&str, &str)] = &[
    ("$match", "{\n  \n}"),
    ("$project", "{\n  field: 1\n}"),
    ("$addFields", "{\n  newField: \"$field\"\n}"),
    ("$set", "{\n  field: \"value\"\n}"),
    ("$unset", "\"field\""),
    ("$group", "{\n  _id: \"$field\",\n  count: { $sum: 1 }\n}"),
    ("$sort", "{\n  field: -1\n}"),
    ("$limit", "10"),
    ("$skip", "10"),
    ("$unwind", "\"$arrayField\""),
    ("$lookup", "{\n  from: \"collection\",\n  localField: \"field\",\n  foreignField: \"_id\",\n  as: \"joined\"\n}"),
    ("$count", "\"count\""),
    ("$sortByCount", "\"$field\""),
    ("$replaceRoot", "{\n  newRoot: \"$field\"\n}"),
    ("$sample", "{\n  size: 10\n}"),
    ("$facet", "{\n  facetName: [\n    { $count: \"count\" }\n  ]\n}"),
    ("$bucket", "{\n  groupBy: \"$field\",\n  boundaries: [0, 10, 100],\n  default: \"other\"\n}"),
    ("$search", "{\n  index: \"default\",\n  text: {\n    query: \"word\",\n    path: \"field\"\n  }\n}"),
    ("$searchMeta", "{\n  index: \"default\",\n  exists: { path: \"field\" },\n  count: { type: \"total\" }\n}"),
    (
        "$vectorSearch",
        "{\n  index: \"vector_index\",\n  path: \"embedding\",\n  queryVector: [0.1, 0.2, 0.3],\n  numCandidates: 100,\n  limit: 10\n}",
    ),
    ("$out", "\"outputCollection\""),
    ("$merge", "{\n  into: \"outputCollection\"\n}"),
];

/// The names the suggestions of a stage name list, in their order.
#[must_use]
pub fn stage_template_names() -> Vec<&'static str> {
    STAGE_TEMPLATES.iter().map(|(name, _)| *name).collect()
}

/// Feature: aggregate.stage-template — the template of a stage name, trimmed; `None` when it has none.
#[must_use]
pub fn stage_template(name: &str) -> Option<&'static str> {
    let name = js_trim(name);
    STAGE_TEMPLATES.iter().find(|(each, _)| *each == name).map(|(_, template)| *template)
}

/// Feature: aggregate.stage-template — the body of a stage after its name changes to `name`. `stage_name` and
/// `body` are the stage's when the field was focused: an empty body, or exactly the template of that name, becomes
/// the template of the new name when it has one; any other body is left as it is.
#[must_use]
pub fn body_after_rename(stage_name: &str, body: &str, name: &str) -> String {
    let untouched = js_trim(body).is_empty() || Some(body) == stage_template(stage_name);
    match stage_template(name) {
        Some(template) if untouched => template.to_owned(),
        _ => body.to_owned(),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod aggregate_stage_template {
        use super::super::*;
        use crate::aggregate::mongosh::helpers::no_makers;
        use crate::aggregate::mongosh::parse::value_of;

        #[test]
        fn suggests_the_22_names_match_first_and_merge_last() {
            let names = stage_template_names();
            assert_eq!(names.len(), 22);
            assert_eq!(names.first(), Some(&"$match"));
            assert_eq!(names.last(), Some(&"$merge"));
        }

        #[test]
        fn gives_a_new_stage_renamed_to_lookup_the_four_lines_of_the_template() {
            let body = body_after_rename("$match", stage_template("$match").unwrap_or(""), "$lookup");
            assert_eq!(
                body,
                "{\n  from: \"collection\",\n  localField: \"field\",\n  foreignField: \"_id\",\n  as: \"joined\"\n}"
            );
        }

        #[test]
        fn follows_the_worked_examples() {
            let template = stage_template("$match").unwrap_or("");
            assert_eq!(Some(body_after_rename("$match", template, "$group").as_str()), stage_template("$group"));
            assert_eq!(body_after_rename("$match", "{ status: \"paid\" }", "$group"), "{ status: \"paid\" }");
            assert_eq!(body_after_rename("$match", "", "$limit"), "10");
            assert_eq!(body_after_rename("$match", template, "$densify"), template);
        }

        #[test]
        fn has_templates_that_all_parse() {
            for (name, body) in STAGE_TEMPLATES {
                assert!(value_of(body, &mut no_makers()).is_ok(), "{name}");
            }
        }
    }
}
