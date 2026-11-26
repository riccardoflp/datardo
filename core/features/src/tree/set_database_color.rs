//! Ported from `src/features/tree/set-database-color.ts`
//! Feature: tree.set-database-color
//!
//! Gives one database its own color, shown on its icon and on those of its collections, views, buckets or namespaces
//! without a color of their own, and on their tabs. Started from the node of a MongoDB database with `{ connection,
//! database }`, or of a Redis database with its number; from Go to, on the database of the active tab. **None** is
//! the only way back: the connection's color never reaches an icon (D69), so there is no **Connection's color** here.

use super::color_of::{ColorTarget, own_color};
use super::parts::color_plan::{ColorPlace, arguments_of, color_place_of, color_plan, database_of_shows, name_of};
use super::text;
use crate::connection::parts::color_question::{
    ColorChoice, ColorList, CurrentColor, CustomColorStart, chosen_color, color_question, custom_color_question,
};
use crate::connection::parts::color_text::color_text;
use datardo_shared::color::{ConnectionColor, OwnColor, PresetColor};
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{Answers, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Undo, run};

fn question(connection: &ConnectionView, target: &ColorTarget) -> Outcome {
    color_question(&ColorList {
        title: text::colors::title(&name_of(target)),
        placeholder: if connection.saved.engine == EngineName::Redis {
            text::colors::REDIS_DATABASE_PLACEHOLDER
        } else {
            text::colors::DATABASE_PLACEHOLDER
        }
        .to_owned(),
        current: CurrentColor::Own(own_color(connection, target).cloned().unwrap_or(OwnColor::None)),
        none_description: Some(color_text::DATABASE_NONE.to_owned()),
        follow: None,
    })
}

/// The color **Choose a color** starts on: the database's own color, else blue.
fn start_of(place: &ColorPlace<'_>) -> ConnectionColor {
    match own_color(place.connection, &place.target) {
        Some(OwnColor::Color(own)) => own.clone(),
        _ => ConnectionColor::Preset(PresetColor::Blue),
    }
}

/// Feature: tree.set-database-color — asks the color of the database, then sets its entry in `databaseColors` on the
/// connection (`shop`, or `"3"` for `db3`); **None** removes the entry.
///
/// # Errors
///
/// None: it always decides.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = color_place_of(context, answers, database_of_shows)
        .filter(|place| matches!(place.target, ColorTarget::Database { .. }));
    let Some(place) = place else {
        return Ok(run(Plan {
            title: text::menu::SET_COLOR.to_owned(),
            steps: Vec::new(),
            danger: NO_DANGER,
            touches: None,
            undo: Undo::Cannot { cannot: text::colors::CANNOT_UNDO.to_owned() },
            publishes: false,
            after: Vec::new(),
        }));
    };
    Ok(match chosen_color(answers, &arguments_of(answers)) {
        None | Some(ColorChoice::Follow) => question(place.connection, &place.target),
        Some(ColorChoice::Custom) => {
            custom_color_question(&CustomColorStart { name: name_of(&place.target), start: start_of(&place) })
        }
        Some(ColorChoice::None) => color_plan(&place, None),
        Some(ColorChoice::Color(color)) => color_plan(&place, Some(&OwnColor::Color(color))),
    })
}

/// Feature: tree.set-database-color.
pub const FEATURE: OperationFeature = OperationFeature { id: "tree.set-database-color", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::{assert_json, assert_match, decided, plan_of, question_of};
    use crate::tree::commands::is_offered;
    use crate::tree::set_collection_color::tests::{answers_of, choice, labels_of, plan_collection};
    use crate::tree::testing::{context_of, mongo_connection, redis_connection, state_of, state_with_tab};
    use datardo_shared::json::Json;
    use datardo_shared::state::tabs::TabShows;
    use serde_json::json;

    fn plan_database(connection: &ConnectionView, args: Json, more: Json) -> Json {
        let context = context_of("tree.set-database-color", state_of(std::slice::from_ref(connection), "connected"));
        decided(plan(&context, &answers_of(connection, args, more)))
    }

    mod tree_set_database_color {
        use super::*;

        #[test]
        fn asks_the_color_of_shop_the_presets_none_described_no_color_of_its_own_and_current_custom_color() {
            let outcome = plan_database(&mongo_connection(json!({})), json!({ "database": "shop" }), json!({}));
            assert_eq!(question_of(&outcome)["title"], "Color of shop");
            let labels = labels_of(&outcome);
            assert_eq!(labels[labels.len() - 3..], ["Gray", "None", "Custom color…"]);
            assert_eq!(choice(&outcome, "none")["description"], "No color of its own · current");
        }

        #[test]
        fn writes_teal_on_shop_of_local() {
            let outcome =
                plan_database(&mongo_connection(json!({})), json!({ "database": "shop" }), json!({ "color": "teal" }));
            assert_json(
                &plan_of(&outcome)["steps"],
                &json!([{
                    "kind": "app",
                    "action": "tree.set-color",
                    "args": { "connection": "c-local", "map": "databaseColors", "key": "shop", "color": "teal" },
                    "text": "set the color of the database shop on Local to teal",
                }]),
            );
        }

        #[test]
        fn writes_green_on_db3_of_cache_local_under_3() {
            let outcome = plan_database(&redis_connection(json!({})), json!({ "database": 3 }), json!({}));
            assert_eq!(question_of(&outcome)["title"], "Color of db3");
            assert_eq!(
                question_of(&outcome)["fields"][0]["label"],
                "Shown on its icon in the tree, and on its namespaces and its tabs"
            );
            let plan = plan_of(&plan_database(
                &redis_connection(json!({})),
                json!({ "database": 3 }),
                json!({ "color": "green" }),
            ));
            assert_match(
                &plan["steps"][0],
                &json!({
                    "args": { "connection": "c-cache", "map": "databaseColors", "key": "3", "color": "green" },
                    "text": "set the color of db3 on Cache local to green",
                }),
            );
        }

        #[test]
        fn removes_the_entry_for_none_and_describes_an_entry_none_read_from_a_file_as_none_and_current() {
            let teal = mongo_connection(json!({ "databaseColors": { "shop": "teal" } }));
            let plan = plan_of(&plan_database(&teal, json!({ "database": "shop" }), json!({ "color": "none" })));
            assert_match(
                &plan["steps"][0],
                &json!({ "args": { "color": null }, "text": "remove the color of the database shop on Local" }),
            );
            let none = mongo_connection(json!({ "databaseColors": { "shop": "none" } }));
            let outcome = plan_database(&none, json!({ "database": "shop" }), json!({}));
            assert_eq!(choice(&outcome, "none")["description"], "No color of its own · current");
        }

        #[test]
        fn offers_database_s_color_described_none_on_orders_when_shop_s_own_color_is_none() {
            let none = mongo_connection(json!({ "color": "red", "databaseColors": { "shop": "none" } }));
            let outcome = plan_collection(&none, json!({ "database": "shop", "collection": "orders" }), json!({}));
            assert_match(
                &choice(&outcome, "follow"),
                &json!({ "label": "Database's color", "description": "none · current" }),
            );
        }

        #[test]
        fn is_offered_from_go_to_on_the_database_of_the_keys_tab_and_sets_it_on_a_read_only_connection() {
            let read_only = redis_connection(json!({ "readOnly": true }));
            let shows = TabShows::Keys {
                connection: read_only.saved.id.clone(),
                database: 3,
                namespace: None,
                separator: ":".to_owned(),
            };
            let state = state_with_tab(&read_only, Some(shows));
            assert_eq!(is_offered(&state, "tree.set-database-color"), Some(true));
            let mut answers = Answers::new();
            answers.insert("color".to_owned(), json!("green"));
            let plan = plan_of(&decided(plan(&context_of("tree.set-database-color", state), &answers)));
            let kinds: Vec<&Json> = plan["steps"].as_array().into_iter().flatten().map(|step| &step["kind"]).collect();
            assert_eq!(kinds, [&json!("app")]);
        }
    }
}
