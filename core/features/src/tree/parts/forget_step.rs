//! Ported from `src/features/tree/parts/forget-step.ts`
//! The app step that follows a drop made from Datardo (`manage.drop-collection`, `manage.drop-database`,
//! `gridfs.drop-bucket`): it forgets what Datardo keeps on the connection for what was dropped, and its formatting rules
//! (`table.format-scopes`), naming what it has (`forget the color, the exclusion from searches and the formatting rules
//! of shop.orders`). The plan has it only when there is something to forget, after the server's steps, so that it runs
//! only when they succeeded.

use crate::table::format_scopes::{DroppedCollections, has_rules_of};
use crate::tree::color_of::{ColoredConnection, Dropped, has_colors_of};
use crate::tree::excluded::{ExcludingConnection, has_exclusions_of};
use crate::tree::text;
use datardo_shared::feature::AppStep;
use datardo_shared::formatting_rules::KeptFormatting;
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use serde_json::json;

/// How the step names what was dropped: `shop.orders`, `the GridFS bucket shop.fs`, `shop and its collections`.
fn words_of(dropped: &Dropped) -> String {
    match dropped {
        Dropped::Collection { database, collection } => format!("{database}.{collection}"),
        Dropped::Bucket { database, bucket } => text::colors::bucket(database, bucket),
        Dropped::Database { database } => text::colors::database_and_collections(database),
    }
}

fn args_of(connection: &ConnectionId, dropped: &Dropped) -> Json {
    match dropped {
        Dropped::Collection { database, collection } => {
            json!({ "connection": connection, "database": database, "collection": collection })
        }
        Dropped::Bucket { database, bucket } => {
            json!({ "connection": connection, "database": database, "bucket": bucket })
        }
        Dropped::Database { database } => json!({ "connection": connection, "database": database }),
    }
}

/// Whether Datardo keeps formatting rules for what is dropped (`table.format-scopes`).
fn has_formatting_of(formatting: &KeptFormatting, connection: &ConnectionId, dropped: &Dropped) -> bool {
    match dropped {
        Dropped::Collection { database, collection } => has_rules_of(
            formatting,
            connection.as_str(),
            database,
            DroppedCollections::Named(std::slice::from_ref(collection)),
        ),
        Dropped::Bucket { database, bucket } => has_rules_of(
            formatting,
            connection.as_str(),
            database,
            DroppedCollections::Named(&[format!("{bucket}.files"), format!("{bucket}.chunks")]),
        ),
        Dropped::Database { database } => {
            has_rules_of(formatting, connection.as_str(), database, DroppedCollections::WholeDatabase)
        }
    }
}

/// The step that forgets the colors, the exclusions from searches and the formatting rules of what is dropped
/// (`tree.color-of`, `tree.excluded`, `table.format-scopes`), naming those it has; none when the connection keeps none
/// of them for it. `connection` is the connection's maps and `id` its identifier; `formatting` is every rule kept
/// (`no_formatting()` when the caller has none).
#[must_use]
pub fn forget_step(
    connection: &(impl ColoredConnection + ExcludingConnection),
    id: &ConnectionId,
    dropped: &Dropped,
    formatting: &KeptFormatting,
) -> Vec<AppStep> {
    let several = matches!(dropped, Dropped::Database { .. });
    let mut kept: Vec<&str> = Vec::new();
    if has_colors_of(connection, dropped) {
        kept.push(if several { text::colors::THE_COLORS } else { text::colors::THE_COLOR });
    }
    if has_exclusions_of(connection, dropped) {
        kept.push(if several { text::colors::THE_EXCLUSIONS } else { text::colors::THE_EXCLUSION });
    }
    if has_formatting_of(formatting, id, dropped) {
        kept.push(text::colors::THE_FORMATTING_RULES);
    }
    if kept.is_empty() {
        return Vec::new();
    }
    vec![AppStep {
        text: text::colors::forget(&kept, &words_of(dropped)),
        on_failure: None,
        group: None,
        action: "tree.forget-colors".to_owned(),
        args: args_of(id, dropped),
    }]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::format_scopes::with_collection_rules;
    use crate::table::types::TableCollection;
    use crate::tree::testing::mongo_connection;
    use datardo_shared::formatting_rules::{FormatRule, no_formatting};

    mod manage_drop_collection {
        use super::*;

        #[test]
        fn forgets_the_color_the_exclusion_from_searches_and_the_formatting_rules_of_shop_logs_in_one_step() {
            let connection = mongo_connection(json!({
                "databaseColors": {},
                "collectionColors": { "shop.logs": "teal" },
                "exclusions": ["shop.logs"],
            }));
            let place: TableCollection =
                serde_json::from_value(json!({ "connection": "c-local", "database": "shop", "collection": "logs" }))
                    .unwrap_or_else(|error| panic!("{error}"));
            let rule: FormatRule =
                serde_json::from_value(json!({ "id": "r1", "condition": "{ level: \"error\" }", "color": "red" }))
                    .unwrap_or_else(|error| panic!("{error}"));
            let formatting = with_collection_rules(&no_formatting(), &place, vec![rule]);
            let dropped = Dropped::Collection { database: "shop".to_owned(), collection: "logs".to_owned() };
            let steps = forget_step(&connection, &connection.saved.id, &dropped, &formatting);
            let texts: Vec<&str> = steps.iter().map(|step| step.text.as_str()).collect();
            assert_eq!(texts, ["forget the color, the exclusion from searches and the formatting rules of shop.logs"]);
        }
    }

    mod tree_forget_step {
        use super::*;

        #[test]
        fn has_no_step_when_the_connection_keeps_nothing_of_what_is_dropped() {
            let connection = mongo_connection(json!({}));
            let dropped = Dropped::Database { database: "shop".to_owned() };
            assert!(forget_step(&connection, &connection.saved.id, &dropped, &no_formatting()).is_empty());
        }

        #[test]
        fn names_the_colors_of_a_database_and_its_collections_with_the_arguments_of_the_drop() {
            let connection = mongo_connection(json!({ "databaseColors": { "shop": "teal" } }));
            let dropped = Dropped::Database { database: "shop".to_owned() };
            let steps = forget_step(&connection, &connection.saved.id, &dropped, &no_formatting());
            assert_eq!(
                datardo_shared::json::to_json(&steps),
                json!([{
                    "text": "forget the colors of shop and its collections",
                    "action": "tree.forget-colors",
                    "args": { "connection": "c-local", "database": "shop" },
                }])
            );
        }
    }
}
