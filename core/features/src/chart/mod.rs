//! The chart area: what a chart is made from (`chart.options`), the stages that compute it (`chart.pipeline`), and
//! what is drawn of their rows (`chart.data`).

pub mod data;
pub mod draw;
pub mod options;
pub mod pipeline;
pub mod text;
pub mod types;

/// What the tests of the chart area read (`test/unit/chart/replies.ts`): the replies of `chart.draw` recorded from
/// MongoDB 8.2 (`test/fixtures/replies/`, R11.3), as the engine gives them back.
#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
pub(crate) mod testing {
    use crate::schema::js;
    use datardo_shared::json::Json;
    use datardo_shared::text_units::js_number_text;
    use serde_json::json;

    /// The rows of a recorded chart: `bar-tags`, `histogram-4-bins`, …
    pub(crate) fn chart_rows(name: &str) -> Vec<Json> {
        let text = match name {
            "bar-amounts" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-chart-bar-amounts.json"),
            "bar-months" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-chart-bar-months.json"),
            "bar-series" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-chart-bar-series.json"),
            "bar-status" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-chart-bar-status.json"),
            "bar-tags" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-chart-bar-tags.json"),
            "histogram-4-bins" => {
                include_str!("../../../../test/fixtures/replies/mongodb-8.2-chart-histogram-4-bins.json")
            }
            "histogram-dates" => {
                include_str!("../../../../test/fixtures/replies/mongodb-8.2-chart-histogram-dates.json")
            }
            "histogram-one-value" => {
                include_str!("../../../../test/fixtures/replies/mongodb-8.2-chart-histogram-one-value.json")
            }
            "line-series" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-chart-line-series.json"),
            "scatter" => include_str!("../../../../test/fixtures/replies/mongodb-8.2-chart-scatter.json"),
            _ => panic!("no recorded reply {name}"),
        };
        match serde_json::from_str(text).unwrap() {
            Json::Array(rows) => rows,
            _ => panic!("The recorded reply {name} is not a list of documents."),
        }
    }

    /// An Int32 of canonical Extended JSON.
    pub(crate) fn int(value: i64) -> Json {
        json!({ "$numberInt": value.to_string() })
    }

    /// A date of canonical Extended JSON.
    pub(crate) fn date(iso: &str) -> Json {
        json!({ "$date": { "$numberLong": js_number_text(js::date_parse(iso)) } })
    }
}
