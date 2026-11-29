//! The operators that run JavaScript on the server, `$where`, `$function` and `$accumulator`: not a plain read,
//! wherever they are in a filter, a projection or a pipeline, so the MCP server refuses them before anything is sent,
//! whatever `datardo.mcp.readData` says (`mcp.arguments`, `mcp.refuse-write-stages`). Ported from Mongoster 0.11.0's
//! `src/mcp/context.ts › serverScript`, `refuseServerScript`.

use datardo_shared::js::js_entries;
use datardo_shared::json::Json;

/// The operators that run JavaScript on the server.
pub const SERVER_SCRIPT_OPERATORS: [&str; 3] = ["$where", "$function", "$accumulator"];

/// The first operator of a value that runs JavaScript on the server, looked for at any depth, in the order the value
/// is written; `None` when there is none. The value is walked without recursion, so that no depth can overflow.
#[must_use]
pub fn server_script(value: &Json) -> Option<&'static str> {
    let mut waiting: Vec<&Json> = vec![value];
    while let Some(each) = waiting.pop() {
        match each {
            Json::Array(items) => waiting.extend(items.iter().rev()),
            Json::Object(object) => {
                let entries = js_entries(object);
                for (key, _) in &entries {
                    if let Some(operator) = SERVER_SCRIPT_OPERATORS.iter().find(|operator| **operator == key.as_str()) {
                        return Some(operator);
                    }
                }
                waiting.extend(entries.into_iter().rev().map(|(_, inner)| inner));
            }
            _ => {}
        }
    }
    None
}

/// `$where runs JavaScript on the server: Datardo's MCP server only runs plain reads.`
#[must_use]
pub fn server_script_sentence(operator: &str) -> String {
    format!("{operator} runs JavaScript on the server: Datardo's MCP server only runs plain reads.")
}

/// The refusal of a value with an operator that runs JavaScript on the server; `None` when it has none.
#[must_use]
pub fn server_script_problem(value: &Json) -> Option<String> {
    server_script(value).map(server_script_sentence)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn finds_an_operator_that_runs_javascript_at_any_depth() {
        assert_eq!(server_script(&json!({ "$where": "true" })), Some("$where"));
        assert_eq!(
            server_script(&json!({ "$and": [{ "a": 1 }, { "$expr": { "$function": { "body": "x", "args": [] } } }] })),
            Some("$function")
        );
        assert_eq!(
            server_script(&json!([{ "$group": { "_id": null, "x": { "$accumulator": {} } } }])),
            Some("$accumulator")
        );
        assert_eq!(server_script(&json!({ "a": "$where", "b": ["$function"] })), None);
        assert_eq!(server_script(&json!({ "status": "paid" })), None);
    }

    #[test]
    fn walks_a_value_nested_deeper_than_any_stack_without_overflowing() {
        let mut value = json!({ "$where": "1" });
        for _ in 0..5000 {
            let mut object = datardo_shared::json::JsonObject::new();
            object.insert("a".to_owned(), Json::Array(vec![value]));
            value = Json::Object(object);
        }
        assert_eq!(server_script(&value), Some("$where"));
        // Dropping a value this deep would recurse as deep: it is left to the end of the test process.
        std::mem::forget(value);
    }
}
