//! Ported from `src/features/schema/show.ts`
//! Feature: schema.show
//!
//! The Schema section of a collection tab: the line of the analysis and **Sample** in its toolbar, then the fields of
//! the sample in a table, one row per field, with the nested fields under the field they belong to. `view` says what
//! the section shows from its state; `plan` is what Go to starts: the active collection tab shows its Schema section.
//! The fields that are expanded and the size of the sample are kept with the tab, so `view` gives each control the
//! list of expanded fields it leads to.

use crate::schema::sample::{SAMPLE_SIZES, SampleResult};
use crate::schema::share::share;
use crate::schema::text;
use crate::schema::types::{FieldSummary, SchemaSummary, nested_fields};
use crate::schema::view::cells::{TypeValues, TypesCell, types_cell, values_cell};
use datardo_shared::feature::{
    Answers, AppStep, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, run,
};
use datardo_shared::json::{Json, serialize_js_number};
use datardo_shared::state::tabs::{TabShows, active_tab_of};
use datardo_shared::text_units::group_thousands;
use serde::{Deserialize, Serialize};
use serde_json::json;

pub use crate::schema::view::cells::{FilterControl, ValuesContent};

/// The section's tab name, as `tab.activate` takes it.
pub const SCHEMA_SECTION: &str = "schema";

/// What the section is drawn from: what the tab keeps, and the last analysis.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SchemaSectionState {
    /// The size chosen in **Sample**.
    #[serde(serialize_with = "serialize_js_number")]
    pub size: f64,
    /// The labels of the fields whose nested fields are shown.
    pub expanded: Vec<String>,
    /// Whether a sample is read now.
    pub running: bool,
    /// The last analysis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<SampleResult>,
    /// The message of the server's error of the last analysis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Whether the filter of the query bar is not valid: it is marked, and the previous table stays.
    pub invalid_filter: bool,
    /// Whether the last analysis was cancelled.
    pub cancelled: bool,
    /// Whether the tab is of a view, which has no validation rules.
    pub view: bool,
}

/// Whether the nested fields of a row are shown, and the expanded fields a click leads to.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Toggle {
    /// Whether they are shown.
    pub expanded: bool,
    /// The expanded fields after a click.
    pub next: Vec<String>,
}

/// How much of the documents have a field.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Present {
    /// The part, from 0 to 1.
    #[serde(serialize_with = "serialize_js_number")]
    pub part: f64,
    /// As a share.
    pub share: String,
    /// Its explanation.
    pub hint: String,
}

/// One row of the table.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SchemaRow {
    /// How many fields it is nested in.
    pub depth: u32,
    /// The name shown: the field's own name, or the label for a field of the documents.
    pub name: String,
    /// The whole path, shown on hover: `items[].sku`.
    pub label: String,
    /// Present when it has nested fields: whether they are shown, and the expanded fields a click leads to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toggle: Option<Toggle>,
    /// *(500+ fields)* after the name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub more_fields: Option<String>,
    /// How much of the documents have it.
    pub present: Present,
    /// Its types.
    pub types: TypesCell,
    /// What is shown of its values.
    pub values: Vec<TypeValues>,
}

/// A size of **Sample**.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct SampleSizeChoice {
    /// The size.
    pub size: u64,
    /// As written.
    pub label: String,
    /// Whether it is chosen.
    pub chosen: bool,
}

/// **Sample** in the toolbar.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct SampleControl {
    /// Its label.
    pub label: String,
    /// Its hint.
    pub hint: String,
    /// Its sizes.
    pub sizes: Vec<SampleSizeChoice>,
    /// Always `schema.sample@toolbar`.
    pub element: String,
}

/// A button with a label alone.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct LabelOnly {
    /// Its label.
    pub label: String,
}

/// **Generate…** in the toolbar.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct GenerateControl {
    /// Its label.
    pub label: String,
    /// Whether it can be clicked.
    pub enabled: bool,
    /// Always `transfer.generate@toolbar`.
    pub element: String,
}

/// A button that sets the expanded fields.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ExpandControl {
    /// Its label.
    pub label: String,
    /// The expanded fields after a click.
    pub next: Vec<String>,
}

/// The toolbar of the section.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SchemaToolbar {
    /// The line of the analysis.
    pub line: String,
    /// **Sample**.
    pub sample: SampleControl,
    /// Not on a view. Its card names no place in this toolbar, so it carries no element.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub validation_rules: Option<LabelOnly>,
    /// **Generate…**.
    pub generate: GenerateControl,
    /// **Expand all**.
    pub expand_all: ExpandControl,
    /// **Collapse all**.
    pub collapse_all: ExpandControl,
}

/// The button of the query bar while the section is shown.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct QueryBarButton {
    /// Its label.
    pub label: String,
    /// Always `schema.sample@query-bar`.
    pub element: String,
}

/// What the section says after a cancel.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CancelledLine {
    /// The text.
    pub text: String,
    /// The button that runs it again.
    pub run_again: String,
    /// Always `schema.sample@toolbar`.
    pub element: String,
}

/// What the Schema section shows.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SchemaSectionView {
    /// The toolbar.
    pub toolbar: SchemaToolbar,
    /// The button of the query bar while the section is shown.
    pub query_bar_button: QueryBarButton,
    /// Whether the filter is marked.
    pub invalid_filter: bool,
    /// The text shown in place of the table, or above the table that stays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// What it says after a cancel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancelled: Option<CancelledLine>,
    /// The headers of the columns.
    pub columns: Vec<String>,
    /// The rows.
    pub rows: Vec<SchemaRow>,
    /// Whether the rows are those of the previous analysis while a sample is read.
    pub dimmed: bool,
    /// The note under the table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[allow(clippy::cast_precision_loss)]
fn number(count: u64) -> f64 {
    count as f64
}

/// The line of an analysis: *Random sample of 1,000 out of 52,310 documents · 84 ms* or *All 4 documents · 12 ms*.
#[must_use]
pub fn analysis_line(result: &SampleResult) -> String {
    let analyzed = number(result.summary.analyzed);
    let what =
        if result.out_of > analyzed { text::line::sample(analyzed, result.out_of) } else { text::line::all(analyzed) };
    format!("{what} · {}", text::line::time(result.milliseconds))
}

fn expandable_of(fields: &[&FieldSummary]) -> Vec<String> {
    fields
        .iter()
        .flat_map(|field| {
            let nested = nested_fields(field);
            if nested.is_empty() {
                vec![]
            } else {
                let mut labels = vec![field.label.clone()];
                labels.extend(expandable_of(&nested));
                labels
            }
        })
        .collect()
}

/// The labels of every field that has nested fields, at every level.
#[must_use]
pub fn expandable_labels(fields: &[FieldSummary]) -> Vec<String> {
    expandable_of(&fields.iter().collect::<Vec<_>>())
}

fn present_of(field: &FieldSummary) -> Present {
    let (count, of) = (number(field.count), number(field.of));
    Present {
        part: if field.of == 0 { 0.0 } else { count / of },
        share: share(count, of),
        hint: if field.count < field.of { text::present::some(count, of) } else { text::present::all(of) },
    }
}

fn shown_name(field: &FieldSummary, parent: Option<&str>) -> String {
    let Some(parent) = parent else {
        return field.label.clone();
    };
    // `label.slice(parent.length)`, counted in UTF-16 code units as JavaScript counts them.
    let units: Vec<u16> = field.label.encode_utf16().skip(parent.encode_utf16().count()).collect();
    let rest = String::from_utf16_lossy(&units);
    let rest = rest.strip_prefix("[]").unwrap_or(&rest);
    rest.strip_prefix('.').unwrap_or(rest).to_owned()
}

fn rows_of(fields: &[&FieldSummary], expanded: &[String], depth: u32, parent: Option<&str>) -> Vec<SchemaRow> {
    fields
        .iter()
        .flat_map(|field| {
            let nested = nested_fields(field);
            let open = expanded.contains(&field.label);
            let next: Vec<String> = if open {
                expanded.iter().filter(|label| **label != field.label).cloned().collect()
            } else {
                expanded.iter().cloned().chain([field.label.clone()]).collect()
            };
            let row = SchemaRow {
                depth,
                name: shown_name(field, parent),
                label: field.label.clone(),
                toggle: (!nested.is_empty()).then_some(Toggle { expanded: open, next }),
                more_fields: (field.more_fields == Some(true)).then(|| text::MORE_FIELDS.to_owned()),
                present: present_of(field),
                types: types_cell(field),
                values: values_cell(field),
            };
            let mut rows = vec![row];
            if open {
                rows.extend(rows_of(&nested, expanded, depth + 1, Some(&field.label)));
            }
            rows
        })
        .collect()
}

fn message_of(state: &SchemaSectionState, summary: Option<&SchemaSummary>) -> Option<String> {
    if state.invalid_filter {
        return Some(text::refusals::INVALID_FILTER.to_owned());
    }
    if let Some(error) = &state.error {
        return Some(error.clone());
    }
    summary
        .is_some_and(|summary| summary.analyzed == 0 && !state.running)
        .then(|| text::states::NO_DOCUMENTS.to_owned())
}

fn line_of(state: &SchemaSectionState) -> String {
    if state.running {
        return text::ANALYZING.to_owned();
    }
    state.result.as_ref().map_or_else(String::new, analysis_line)
}

/// Feature: schema.show — what the Schema section shows.
#[must_use]
pub fn view(state: &SchemaSectionState) -> SchemaSectionView {
    let summary = state.result.as_ref().map(|result| &result.summary);
    let message = message_of(state, summary);
    let table_replaced = state.error.is_some() && !state.invalid_filter;
    let fields: Vec<&FieldSummary> = match summary {
        Some(summary) if !table_replaced => summary.fields.iter().collect(),
        _ => vec![],
    };
    #[allow(clippy::cast_precision_loss)]
    let sizes = SAMPLE_SIZES
        .iter()
        .map(|size| SampleSizeChoice {
            size: *size,
            label: group_thousands(*size as f64),
            chosen: *size as f64 == state.size,
        })
        .collect();
    SchemaSectionView {
        toolbar: SchemaToolbar {
            line: line_of(state),
            sample: SampleControl {
                label: text::sample::LABEL.to_owned(),
                hint: text::sample::HINT.to_owned(),
                sizes,
                element: "schema.sample@toolbar".to_owned(),
            },
            validation_rules: (!state.view).then(|| LabelOnly { label: text::VALIDATION_RULES.to_owned() }),
            generate: GenerateControl {
                label: text::GENERATE.to_owned(),
                enabled: summary.is_some_and(|summary| summary.analyzed > 0),
                element: "transfer.generate@toolbar".to_owned(),
            },
            expand_all: ExpandControl {
                label: text::EXPAND_ALL.to_owned(),
                next: summary.map_or_else(Vec::new, |summary| expandable_labels(&summary.fields)),
            },
            collapse_all: ExpandControl { label: text::COLLAPSE_ALL.to_owned(), next: vec![] },
        },
        query_bar_button: QueryBarButton {
            label: text::ANALYZE.to_owned(),
            element: "schema.sample@query-bar".to_owned(),
        },
        invalid_filter: state.invalid_filter,
        message,
        cancelled: (state.cancelled && !state.running).then(|| CancelledLine {
            text: text::states::CANCELLED.to_owned(),
            run_again: text::states::RUN_AGAIN.to_owned(),
            element: "schema.sample@toolbar".to_owned(),
        }),
        columns: [text::columns::FIELD, text::columns::PRESENT, text::columns::TYPES, text::columns::VALUES]
            .map(str::to_owned)
            .to_vec(),
        rows: rows_of(&fields, &state.expanded, 0, None),
        dimmed: state.running,
        note: summary
            .is_some_and(|summary| summary.more_fields == Some(true) && !table_replaced)
            .then(|| text::TOO_MANY_FIELDS.to_owned()),
    }
}

/// Feature: schema.show — Go to's **Schema**: the active collection tab shows its Schema section.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    let empty = |title: String, steps: Vec<Step>| Plan {
        title,
        steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::NOTHING_RECORDED.to_owned() },
        publishes: false,
        after: vec![],
    };
    let Some(tab) = active_tab_of(&context.state.tabs) else {
        return Ok(run(empty(text::SECTION.to_owned(), vec![])));
    };
    let TabShows::Collection { collection, .. } = &tab.shows else {
        return Ok(run(empty(text::SECTION.to_owned(), vec![])));
    };
    Ok(run(empty(
        text::show::plan(collection),
        vec![Step::App(AppStep {
            text: text::show::step(collection),
            on_failure: None,
            group: None,
            action: "tab.activate".to_owned(),
            args: json!({ "tab": tab.id, "section": Json::String(SCHEMA_SECTION.to_owned()) }),
        })],
    )))
}

/// The feature, as the runner starts it.
pub const SHOW: OperationFeature = OperationFeature { id: "schema.show", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
pub(crate) mod testing {
    //! The states of the Schema section the tests draw.

    use super::*;
    use crate::schema::analyze::{AnalyzeOptions, schema_summary};

    /// The result of a sample of these documents, out of `out_of`, in `milliseconds`.
    pub fn result_of(documents: &[Json], out_of: f64, milliseconds: f64) -> SampleResult {
        SampleResult { summary: schema_summary(documents, AnalyzeOptions::default()), out_of, milliseconds }
    }

    /// The state of the section with Sample at 1,000, nothing expanded, showing `result`.
    pub fn state_of(result: Option<SampleResult>) -> SchemaSectionState {
        SchemaSectionState {
            size: 1000.0,
            expanded: vec![],
            running: false,
            result,
            error: None,
            invalid_filter: false,
            cancelled: false,
            view: false,
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod schema_show {
        use super::super::testing::{result_of, state_of};
        use super::super::*;
        use crate::connection::testing::assert_match;
        use crate::schema::testing::{context_in_tab, context_on, int, schema_documents};
        use crate::schema::types::BsonType;
        use crate::schema::view::cells::{date_text, value_text};
        use datardo_shared::json::to_json;

        fn worked_example() -> SampleResult {
            let documents = schema_documents("worked-example");
            #[allow(clippy::cast_precision_loss)]
            let out_of = documents.len() as f64;
            result_of(&documents, out_of, 12.0)
        }

        fn state() -> SchemaSectionState {
            state_of(Some(worked_example()))
        }

        fn with_result(documents: &[Json]) -> SchemaSectionState {
            #[allow(clippy::cast_precision_loss)]
            let out_of = documents.len() as f64;
            state_of(Some(result_of(documents, out_of, 12.0)))
        }

        fn row_of<'a>(rows: &'a [SchemaRow], label: &str) -> &'a SchemaRow {
            rows.iter().find(|each| each.label == label).unwrap_or_else(|| panic!("No row {label}"))
        }

        fn content_of(row: &SchemaRow) -> Option<&ValuesContent> {
            row.values.first().map(|each| &each.content)
        }

        fn chips(values: &[crate::schema::view::cells::ValueChip]) -> Vec<(String, Option<String>)> {
            values.iter().map(|chip| (chip.text.clone(), chip.share.clone())).collect()
        }

        fn names(rows: &[SchemaRow]) -> Vec<&str> {
            rows.iter().map(|row| row.name.as_str()).collect()
        }

        #[test]
        fn shows_all_4_documents_and_a_time_and_one_row_per_field_of_the_worked_example_in_its_order() {
            let shown = view(&state());
            assert_eq!(shown.toolbar.line, "All 4 documents · 12 ms");
            assert_eq!(shown.columns, vec!["Field", "Present", "Types", "Values"]);
            assert_eq!(names(&shown.rows), vec!["_id", "status", "total", "qty", "address", "items", "tags"]);
            assert_eq!(
                to_json(&shown.query_bar_button),
                json!({ "label": "Analyze", "element": "schema.sample@query-bar" })
            );
        }

        #[test]
        fn reads_random_sample_of_1_000_out_of_52_310_documents_with_sample_at_1_000() {
            let documents: Vec<Json> = (0..1000).map(|index| json!({ "n": int(index) })).collect();
            let shown = view(&state_of(Some(result_of(&documents, 52_310.0, 84.0))));
            assert_eq!(shown.toolbar.line, "Random sample of 1,000 out of 52,310 documents · 84 ms");
            assert_eq!(
                to_json(&shown.toolbar.sample.sizes),
                json!([
                    { "size": 100, "label": "100", "chosen": false },
                    { "size": 1000, "label": "1,000", "chosen": true },
                    { "size": 10_000, "label": "10,000", "chosen": false },
                ])
            );
            assert_match(
                &shown.toolbar.sample,
                &json!({
                    "label": "Sample",
                    "hint": "Documents analyzed: a random sample when more match the filter",
                    "element": "schema.sample@toolbar",
                }),
            );
        }

        #[test]
        fn shows_qty_at_50_in_2_of_4_missing_in_2_and_status_at_100_in_all_4() {
            let shown = view(&state());
            assert_eq!(
                to_json(&row_of(&shown.rows, "qty").present),
                json!({ "part": 0.5, "share": "50%", "hint": "In 2 of 4, missing in 2" })
            );
            assert_eq!(
                to_json(&row_of(&shown.rows, "status").present),
                json!({ "part": 1, "share": "100%", "hint": "In all 4" })
            );
        }

        #[test]
        fn shows_total_with_a_bar_of_three_types_and_their_shares_and_status_with_string_alone() {
            let shown = view(&state());
            let total = &row_of(&shown.rows, "total").types;
            assert!(total.bar);
            assert_eq!(
                total.chips.iter().map(|chip| chip.label.as_str()).collect::<Vec<_>>(),
                vec!["double 50%", "int 25%", "null 25%"]
            );
            assert_match(
                &total.chips[0],
                &json!({
                    "hint": "Filter on total of type double",
                    "filter": {
                        "element": "schema.filter-from-value@table",
                        "path": "total",
                        "click": { "kind": "type", "type": "double" },
                    },
                }),
            );
            assert_match(
                &row_of(&shown.rows, "status").types,
                &json!({ "bar": false, "chips": [{ "label": "string" }] }),
            );
        }

        #[test]
        fn shows_the_values_of_status_with_their_shares_and_id_as_all_distinct_with_three_of_them() {
            let shown = view(&state());
            let Some(ValuesContent::Values { values, more }) = content_of(row_of(&shown.rows, "status")) else {
                panic!("Expected values")
            };
            assert_eq!(
                chips(values),
                vec![("\"paid\"".to_owned(), Some("75%".to_owned())), ("\"new\"".to_owned(), Some("25%".to_owned()))]
            );
            assert_eq!(values[0].hint.as_deref(), Some("\"paid\": 3 of 4. Click to filter on it."));
            assert_eq!(*more, None);
            let Some(ValuesContent::AllDistinct { label, values }) = content_of(row_of(&shown.rows, "_id")) else {
                panic!("Expected all distinct")
            };
            assert_eq!(label, "all distinct, e.g.");
            assert_eq!(
                chips(values),
                vec![
                    ("ObjectId(\"65f1c0de9a1b2c3d4e5f6a01\")".to_owned(), None),
                    ("ObjectId(\"65f1c0de9a1b2c3d4e5f6a02\")".to_owned(), None),
                    ("ObjectId(\"65f1c0de9a1b2c3d4e5f6a03\")".to_owned(), None),
                ]
            );
        }

        #[test]
        fn shows_tags_with_1_2_elements_avg_1_5_the_type_string_and_the_values_a_67_and_b_33() {
            let shown = view(&state());
            let Some(ValuesContent::Array { lengths, elements: Some(elements) }) =
                content_of(row_of(&shown.rows, "tags"))
            else {
                panic!("Expected an array")
            };
            assert_eq!(lengths, "1–2 elements, avg 1.5");
            assert_match(&elements.types, &json!({ "bar": false, "chips": [{ "label": "string" }] }));
            let Some(ValuesContent::Values { values, .. }) = elements.values.first().map(|each| &each.content) else {
                panic!("Expected values")
            };
            assert_eq!(
                chips(values),
                vec![("\"a\"".to_owned(), Some("67%".to_owned())), ("\"b\"".to_owned(), Some("33%".to_owned()))]
            );
            assert_eq!(
                to_json(&values[0].filter),
                json!({
                    "element": "schema.filter-from-value@table",
                    "path": "tags",
                    "click": { "kind": "value", "value": "a" },
                })
            );
        }

        #[test]
        fn shows_the_fields_of_address_and_of_the_items_under_them_on_a_click_with_their_paths_on_hover() {
            let rows = view(&state()).rows;
            let address = row_of(&rows, "address");
            assert_eq!(to_json(&address.toggle), json!({ "expanded": false, "next": ["address"] }));
            assert_eq!(to_json(&content_of(address)), json!({ "kind": "object", "fields": "{ 2 fields }" }));
            assert_eq!(
                address
                    .values
                    .iter()
                    .map(|each| (each.type_, to_json(&each.content)["kind"].clone()))
                    .collect::<Vec<_>>(),
                vec![(Some(BsonType::Object), json!("object")), (Some(BsonType::String), json!("values"))]
            );
            let mut opened_state = state();
            opened_state.expanded = address.toggle.as_ref().map(|toggle| toggle.next.clone()).unwrap_or_default();
            let opened = view(&opened_state).rows;
            assert_eq!(row_of(&opened, "address").toggle.as_ref().map(|toggle| toggle.expanded), Some(true));
            assert_match(
                row_of(&opened, "address.city"),
                &json!({ "depth": 1, "name": "city", "present": { "share": "100%", "hint": "In all 2" } }),
            );
            assert_match(
                row_of(&opened, "address.zip"),
                &json!({ "name": "zip", "present": { "share": "50%", "hint": "In 1 of 2, missing in 1" } }),
            );
            let mut items_state = state();
            items_state.expanded = vec!["items".to_owned()];
            let items = view(&items_state).rows;
            let nested: Vec<(&str, &str)> =
                items.iter().filter(|row| row.depth == 1).map(|row| (row.name.as_str(), row.label.as_str())).collect();
            assert_eq!(nested, vec![("sku", "items[].sku"), ("qty", "items[].qty")]);
            assert_eq!(row_of(&items, "items[].sku").types.chips[0].filter.path, "items.sku");
            assert_eq!(row_of(&rows, "status").toggle, None);
        }

        #[test]
        fn expands_every_field_with_nested_fields_at_every_level_and_collapses_them_all() {
            let deep =
                vec![json!({ "a": { "b": { "c": int(1) } }, "list": [{ "x": { "y": int(2) } }], "flat": int(3) })];
            let shown = view(&with_result(&deep));
            assert_eq!(shown.toolbar.expand_all.next, vec!["a", "a.b", "list", "list[].x"]);
            let mut all_state = with_result(&deep);
            all_state.expanded.clone_from(&shown.toolbar.expand_all.next);
            let all = view(&all_state);
            assert_eq!(
                all.rows.iter().map(|row| (row.depth, row.name.as_str())).collect::<Vec<_>>(),
                vec![(0, "a"), (1, "b"), (2, "c"), (0, "list"), (1, "x"), (2, "y"), (0, "flat")]
            );
            let mut none_state = with_result(&deep);
            none_state.expanded.clone_from(&all.toolbar.collapse_all.next);
            assert_eq!(names(&view(&none_state).rows), vec!["a", "list", "flat"]);
        }

        #[test]
        fn shows_100_integers_from_18_to_77_as_a_histogram_of_13_bars_with_18_and_77_under_it() {
            let documents: Vec<Json> = (0..100_i64)
                .map(|index| json!({ "age": int(18 + ((59 * index) as f64 / 99.0).round() as i64) }))
                .collect();
            let shown = view(&with_result(&documents));
            let Some(ValuesContent::Histogram { bars, smallest, largest }) = content_of(row_of(&shown.rows, "age"))
            else {
                panic!("Expected a histogram")
            };
            assert_eq!(bars.len(), 13);
            assert_eq!((smallest.as_str(), largest.as_str()), ("18", "77"));
            assert_eq!(bars.iter().map(|bar| bar.height).fold(f64::NEG_INFINITY, f64::max), 1.0);
            let first = &bars[0];
            let count = first.hint.strip_prefix("15 – 20: ").unwrap();
            let count = count.strip_suffix(". Click to filter on this range.").unwrap();
            assert!(!count.is_empty() && count.chars().all(|each| each.is_ascii_digit()), "{}", first.hint);
            assert_eq!(
                to_json(&first.filter.as_ref().map(|filter| &filter.click)),
                json!({ "kind": "range", "from": int(15), "to": int(20) })
            );
        }

        #[test]
        fn does_not_offer_a_bar_of_an_empty_range() {
            let documents: Vec<Json> =
                [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 100].into_iter().map(|each| json!({ "n": int(each) })).collect();
            let shown = view(&with_result(&documents));
            let Some(ValuesContent::Histogram { bars, .. }) = content_of(row_of(&shown.rows, "n")) else {
                panic!("Expected a histogram")
            };
            assert!(bars.iter().any(|bar| bar.count == 0));
            assert!(bars.iter().all(|bar| (bar.count == 0) == bar.filter.is_none()));
        }

        #[test]
        fn writes_12_more_when_other_values_were_seen_and_990_more_beyond_the_thousandth() {
            let values = |length: usize| -> Vec<Json> {
                (0..length)
                    .map(|index| json!({ "s": if index < 2 { "same".to_owned() } else { format!("v{index}") } }))
                    .collect()
            };
            let few = view(&with_result(&values(22)));
            let Some(ValuesContent::Values { more, .. }) = content_of(row_of(&few.rows, "s")) else {
                panic!("Expected values")
            };
            assert_eq!(more.as_deref(), Some("+11 more"));
            let many = view(&with_result(&values(1200)));
            let Some(ValuesContent::Values { more, .. }) = content_of(row_of(&many.rows, "s")) else {
                panic!("Expected values")
            };
            assert_eq!(more.as_deref(), Some("+990+ more"));
        }

        #[test]
        fn hides_validation_rules_on_a_view_where_the_analysis_works_and_enables_generate_once_a_document_is_shown() {
            let mut on_view_state = state();
            on_view_state.view = true;
            let on_view = view(&on_view_state);
            assert_eq!(on_view.toolbar.validation_rules, None);
            assert_eq!(on_view.rows.len(), 7);
            assert_eq!(
                to_json(&on_view.toolbar.generate),
                json!({ "label": "Generate…", "enabled": true, "element": "transfer.generate@toolbar" })
            );
            assert_eq!(to_json(&view(&state()).toolbar.validation_rules), json!({ "label": "Validation rules…" }));
            assert!(!view(&state_of(None)).toolbar.generate.enabled);
            assert!(!view(&with_result(&[])).toolbar.generate.enabled);
        }

        #[test]
        fn shows_analyzing_with_the_previous_table_dimmed_while_a_sample_is_read() {
            let mut running = state();
            running.running = true;
            let shown = view(&running);
            assert_eq!(shown.toolbar.line, "Analyzing…");
            assert!(shown.dimmed);
            assert_eq!(shown.rows.len(), 7);
        }

        #[test]
        fn shows_all_0_documents_and_no_documents_match_the_filter_when_none_matches() {
            let shown = view(&state_of(Some(result_of(&[], 0.0, 3.0))));
            assert_eq!(shown.toolbar.line, "All 0 documents · 3 ms");
            assert_eq!(shown.message.as_deref(), Some("No documents match the filter."));
            assert!(shown.rows.is_empty());
        }

        #[test]
        fn marks_a_filter_that_is_not_valid_and_keeps_the_previous_table() {
            let mut invalid = state();
            invalid.invalid_filter = true;
            let shown = view(&invalid);
            assert_match(
                &shown,
                &json!({ "invalidFilter": true, "message": "Invalid query syntax — check the highlighted field." }),
            );
            assert_eq!(shown.rows.len(), 7);
        }

        #[test]
        fn shows_the_error_of_the_server_in_place_of_the_table_and_run_again_after_a_cancel() {
            let mut failed = state();
            failed.error = Some("not authorized on shop".to_owned());
            let shown = view(&failed);
            assert_eq!(shown.message.as_deref(), Some("not authorized on shop"));
            assert!(shown.rows.is_empty());
            let mut cancelled = state();
            cancelled.cancelled = true;
            assert_eq!(
                to_json(&view(&cancelled).cancelled),
                json!({ "text": "Cancelled", "runAgain": "Run again", "element": "schema.sample@toolbar" })
            );
        }

        #[test]
        fn writes_the_mark_of_a_field_with_more_than_500_names_and_the_note_of_a_sample_with_more() {
            let wide: serde_json::Map<String, Json> = (0..600).map(|index| (format!("f{index}"), int(index))).collect();
            let nested = view(&with_result(&[json!({ "inner": wide })]));
            assert_eq!(row_of(&nested.rows, "inner").more_fields.as_deref(), Some("(500+ fields)"));
            assert_eq!(nested.note, None);
            assert_eq!(
                view(&with_result(&[Json::Object(wide)])).note.as_deref(),
                Some("Too many different fields: only the first 500 were analyzed.")
            );
        }

        #[test]
        fn writes_values_in_mongosh_syntax_numbers_as_numbers_and_dates_short() {
            assert_eq!(value_text(&json!({ "$numberDouble": "7.0" }), BsonType::Double), "7");
            assert_eq!(value_text(&json!({ "$numberLong": "9007199254740993" }), BsonType::Long), "9007199254740993");
            assert_eq!(value_text(&json!({ "$numberDecimal": "12.50" }), BsonType::Decimal), "12.50");
            assert_eq!(date_text(1_709_251_200_000.0), "2024-03-01");
            assert_eq!(date_text(1_709_288_400_000.0), "2024-03-01 10:20");
            assert_eq!(date_text(1_709_288_430_000.0), "2024-03-01 10:20:30");
            assert_eq!(
                value_text(&json!({ "$date": { "$numberLong": "1709251200000" } }), BsonType::Date),
                "2024-03-01"
            );
        }

        #[test]
        fn shows_the_schema_section_of_the_active_collection_tab() {
            let Outcome::Run { plan: shown } = plan(&context_in_tab("schema.show", false), &Answers::new()).unwrap()
            else {
                panic!("Expected a plan")
            };
            assert_eq!(
                to_json(&shown.steps),
                json!([{
                    "kind": "app",
                    "text": "show the Schema section of orders",
                    "action": "tab.activate",
                    "args": { "tab": "t1", "section": "schema" },
                }])
            );
            let Outcome::Run { plan: none } = plan(&context_on("schema.show", false), &Answers::new()).unwrap() else {
                panic!("Expected a plan")
            };
            assert!(none.steps.is_empty());
        }

        #[test]
        fn shows_what_typescript_shows() {
            let cases: Json = serde_json::from_str(include_str!("../../tests/fixtures/schema/views.json")).unwrap();
            for case in cases.as_array().unwrap() {
                let state: SchemaSectionState = serde_json::from_value(case["state"].clone()).unwrap();
                assert_eq!(to_json(&view(&state)), case["view"], "{}", case["name"]);
            }
        }
    }
}
