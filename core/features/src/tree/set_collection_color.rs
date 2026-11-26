//! Ported from `src/features/tree/set-collection-color.ts`
//! Feature: tree.set-collection-color
//!
//! Gives one collection, view or GridFS bucket its own color, which takes the place of its database's on its icon in
//! the tree and on the icons of its tabs. Started from the node of the tree with `{ connection, database, collection }`
//! or `{ connection, database, bucket }`; from Go to, on the collection, view or bucket of the active tab. A bucket's
//! color is kept under its `.files` collection.

use super::color_of::{ColorTarget, color_of, own_color};
use super::parts::color_plan::{ColorPlace, arguments_of, collection_of_shows, color_place_of, color_plan, name_of};
use super::text;
use crate::connection::color_presets::color_label;
use crate::connection::parts::color_question::{
    ColorChoice, ColorList, CurrentColor, CustomColorStart, Follow, chosen_color, color_question, custom_color_question,
};
use crate::connection::parts::color_text::color_text;
use datardo_shared::color::{ConnectionColor, OwnColor, PresetColor};
use datardo_shared::connection::ConnectionView;
use datardo_shared::feature::{Answers, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Undo, run};

fn described(color: Option<&OwnColor>) -> String {
    match color {
        None | Some(OwnColor::None) => color_text::NO_COLOR.to_owned(),
        Some(OwnColor::Color(color)) => color_label(color).to_lowercase(),
    }
}

/// The list: the presets, **None**, what the collection follows, **Custom color…**.
fn list_of(connection: &ConnectionView, target: &ColorTarget, database: &str) -> ColorList {
    // The key of a MongoDB database in `databaseColors` is its name (`databaseKey`).
    let of_database = connection.saved.database_colors.as_ref().and_then(|colors| colors.get(database));
    ColorList {
        title: text::colors::title(&name_of(target)),
        placeholder: match of_database {
            None => text::colors::COLLECTION_PLACEHOLDER.to_owned(),
            Some(_) => text::colors::collection_instead_of(database),
        },
        current: own_color(connection, target).map_or(CurrentColor::Follow, |own| CurrentColor::Own(own.clone())),
        none_description: Some(color_text::COLLECTION_NONE.to_owned()),
        follow: Some(match of_database {
            None => Follow {
                label: color_text::CONNECTIONS_COLOR.to_owned(),
                color: described(connection.saved.color.clone().map(OwnColor::Color).as_ref()),
            },
            Some(own) => Follow { label: color_text::DATABASES_COLOR.to_owned(), color: described(Some(own)) },
        }),
    }
}

fn nothing() -> Outcome {
    run(Plan {
        title: text::menu::SET_COLOR.to_owned(),
        steps: Vec::new(),
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::colors::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: Vec::new(),
    })
}

/// The color **Choose a color** starts on: the collection's own color, else the color it shows now, else blue.
fn start_of(place: &ColorPlace<'_>) -> ConnectionColor {
    match own_color(place.connection, &place.target) {
        Some(OwnColor::Color(own)) => own.clone(),
        _ => color_of(place.connection, &place.target).color.unwrap_or(ConnectionColor::Preset(PresetColor::Blue)),
    }
}

/// Feature: tree.set-collection-color — asks the color of the collection, view or bucket, then sets its entry in
/// `collectionColors` on the connection: a color, `none`, or removed to follow its database or its connection again.
///
/// # Errors
///
/// None: it always decides.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(place) = color_place_of(context, answers, collection_of_shows) else {
        return Ok(nothing());
    };
    let database = match &place.target {
        ColorTarget::Database { .. } => return Ok(nothing()),
        ColorTarget::Collection { database, .. } | ColorTarget::Bucket { database, .. } => database.clone(),
    };
    Ok(match chosen_color(answers, &arguments_of(answers)) {
        None => color_question(&list_of(place.connection, &place.target, &database)),
        Some(ColorChoice::Custom) => {
            custom_color_question(&CustomColorStart { name: name_of(&place.target), start: start_of(&place) })
        }
        Some(ColorChoice::Follow) => color_plan(&place, None),
        Some(ColorChoice::None) => color_plan(&place, Some(&OwnColor::None)),
        Some(ColorChoice::Color(color)) => color_plan(&place, Some(&OwnColor::Color(color))),
    })
}

/// Feature: tree.set-collection-color.
pub const FEATURE: OperationFeature = OperationFeature { id: "tree.set-collection-color", plan };

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::connection::testing::{assert_json, assert_match, decided, plan_of, question_of};
    use crate::tree::commands::is_offered;
    use crate::tree::testing::{context_of, mongo_connection, state_of, state_with_tab};
    use datardo_shared::feature::first_answers;
    use datardo_shared::json::{Json, JsonObject};
    use datardo_shared::state::tabs::TabShows;
    use serde_json::json;

    /// The outcome of the feature started on the connection with these arguments, and these answers besides.
    pub(crate) fn plan_collection(connection: &ConnectionView, args: Json, more: Json) -> Json {
        let context = context_of("tree.set-collection-color", state_of(std::slice::from_ref(connection), "connected"));
        decided(plan(&context, &answers_of(connection, args, more)))
    }

    /// `{ args: { connection, ...args }, ...more }`.
    pub(crate) fn answers_of(connection: &ConnectionView, args: Json, more: Json) -> Answers {
        let mut all = JsonObject::new();
        all.insert("connection".to_owned(), json!(connection.saved.id));
        all.extend(args.as_object().cloned().unwrap_or_default());
        let mut answers = first_answers(Json::Object(all));
        answers.extend(more.as_object().cloned().unwrap_or_default());
        answers
    }

    /// The choices of the list of a question.
    pub(crate) fn choices_of(outcome: &Json) -> Vec<Json> {
        question_of(outcome)["fields"][0]["choices"].as_array().cloned().unwrap_or_default()
    }

    /// The labels of the choices.
    pub(crate) fn labels_of(outcome: &Json) -> Vec<String> {
        choices_of(outcome).iter().map(|choice| choice["label"].as_str().unwrap_or_default().to_owned()).collect()
    }

    /// The choice of a value.
    pub(crate) fn choice(outcome: &Json, value: &str) -> Json {
        choices_of(outcome).into_iter().find(|choice| choice["value"] == value).unwrap_or(Json::Null)
    }

    fn local() -> ConnectionView {
        mongo_connection(json!({
            "color": "red",
            "databaseColors": { "shop": "teal", "archive": "none" },
            "collectionColors": { "shop.orders": "#1e90ff", "shop.logs": "none", "media.fs.files": "pink" },
        }))
    }

    fn orders() -> Json {
        json!({ "database": "shop", "collection": "orders" })
    }

    mod tree_set_collection_color {
        use super::*;

        #[test]
        fn asks_the_color_of_orders_the_presets_none_connection_s_color_described_red_custom_color() {
            let red = mongo_connection(json!({ "color": "red" }));
            let outcome = plan_collection(&red, orders(), json!({}));
            let question = question_of(&outcome);
            assert_eq!(question["title"], "Color of orders");
            assert_eq!(question["fields"][0]["label"], "Shown on its icon in the tree and on its tabs");
            let labels = labels_of(&outcome);
            assert_eq!(labels[labels.len() - 4..], ["Gray", "None", "Connection's color", "Custom color…"]);
            assert_eq!(choice(&outcome, "none")["description"], "Plain, even in a colored database");
            assert_eq!(choice(&outcome, "follow")["description"], "red · current");
        }

        #[test]
        fn writes_teal_on_shop_orders_of_local_with_its_step() {
            let plan = plan_of(&plan_collection(&mongo_connection(json!({})), orders(), json!({ "color": "teal" })));
            assert_json(
                &plan["steps"],
                &json!([{
                    "kind": "app",
                    "action": "tree.set-color",
                    "args": { "connection": "c-local", "map": "collectionColors", "key": "shop.orders", "color": "teal" },
                    "text": "set the color of shop.orders on Local to teal",
                }]),
            );
            assert_eq!(plan["danger"]["kind"], "none");
            assert_json(&plan["undo"], &json!({ "cannot": "Choose the previous color again." }));
        }

        #[test]
        fn keeps_the_color_of_the_bucket_fs_of_media_under_media_fs_files() {
            let bucket = json!({ "database": "media", "bucket": "fs" });
            let plan =
                plan_of(&plan_collection(&mongo_connection(json!({})), bucket.clone(), json!({ "color": "pink" })));
            assert_match(
                &plan["steps"][0],
                &json!({
                    "args": { "map": "collectionColors", "key": "media.fs.files", "color": "pink" },
                    "text": "set the color of the GridFS bucket media.fs on Local to pink",
                }),
            );
            let asked = plan_collection(&mongo_connection(json!({})), bucket, json!({}));
            assert_eq!(question_of(&asked)["title"], "Color of fs");
        }

        #[test]
        fn writes_none_for_none_in_the_teal_database_shop() {
            let teal = mongo_connection(json!({ "databaseColors": { "shop": "teal" } }));
            let plan = plan_of(&plan_collection(&teal, orders(), json!({ "color": "none" })));
            assert_match(
                &plan["steps"][0],
                &json!({ "args": { "color": "none" }, "text": "set the color of shop.orders on Local to none" }),
            );
        }

        #[test]
        fn offers_database_s_color_described_teal_in_place_of_connection_s_color_and_removes_the_entry_with_it() {
            let teal = mongo_connection(json!({
                "databaseColors": { "shop": "teal" }, "collectionColors": { "shop.orders": "pink" },
            }));
            let outcome = plan_collection(&teal, orders(), json!({}));
            assert_eq!(
                question_of(&outcome)["fields"][0]["label"],
                "Shown on its icon in the tree and on its tabs, instead of the color of the database shop"
            );
            let labels = labels_of(&outcome);
            assert!(labels.iter().any(|label| label == "Database's color"));
            assert!(!labels.iter().any(|label| label == "Connection's color"));
            assert_eq!(choice(&outcome, "follow")["description"], "teal");
            let plan = plan_of(&plan_collection(&teal, orders(), json!({ "color": "follow" })));
            assert_match(
                &plan["steps"][0],
                &json!({
                    "args": { "key": "shop.orders", "color": null },
                    "text": "remove the color of shop.orders on Local",
                }),
            );
        }

        #[test]
        fn opens_choose_a_color_for_custom_color_applies_1e90ff_then_describes_custom_color_with_it() {
            let red = mongo_connection(json!({ "color": "red" }));
            let dialog = question_of(&plan_collection(&red, orders(), json!({ "color": "custom" })));
            assert_match(&dialog, &json!({ "title": "Choose a color", "element": "connection.custom-color@dialog" }));
            assert_json(&dialog["about"], &json!({ "name": "orders", "start": "red" }));
            let applied = plan_collection(&red, orders(), json!({ "color": "custom", "customColor": "#1E90FF" }));
            assert_match(&plan_of(&applied)["steps"][0], &json!({ "args": { "color": "#1e90ff" } }));
            let custom = mongo_connection(json!({ "collectionColors": { "shop.orders": "#1e90ff" } }));
            let last = choices_of(&plan_collection(&custom, orders(), json!({}))).pop().unwrap_or(Json::Null);
            assert_match(&last, &json!({ "label": "Custom color…", "description": "#1e90ff · current" }));
        }

        #[test]
        fn starts_choose_a_color_on_red_for_a_plain_collection_of_a_red_connection_and_on_blue_with_no_color_anywhere()
        {
            let red = mongo_connection(json!({ "color": "red" }));
            let about = question_of(&plan_collection(&red, orders(), json!({ "color": "custom" })))["about"].clone();
            assert_match(&about, &json!({ "start": "red" }));
            let plain = mongo_connection(json!({}));
            let about = question_of(&plan_collection(&plain, orders(), json!({ "color": "custom" })))["about"].clone();
            assert_match(&about, &json!({ "start": "blue" }));
        }

        #[test]
        fn sets_the_color_on_a_read_only_connection_with_an_app_step_and_nothing_for_the_server() {
            let read_only = mongo_connection(json!({ "readOnly": true }));
            let plan = plan_of(&plan_collection(&read_only, orders(), json!({ "color": "teal" })));
            let kinds: Vec<&Json> = plan["steps"].as_array().into_iter().flatten().map(|step| &step["kind"]).collect();
            assert_eq!(kinds, [&json!("app")]);
        }

        #[test]
        fn is_offered_from_go_to_with_the_collection_tab_of_shop_orders_active_and_not_without_one() {
            let shows = TabShows::Collection {
                connection: local().saved.id,
                database: "shop".to_owned(),
                collection: "orders".to_owned(),
                view: None,
            };
            let state = state_with_tab(&local(), Some(shows));
            assert_eq!(is_offered(&state, "tree.set-collection-color"), Some(true));
            assert_eq!(is_offered(&state_with_tab(&local(), None), "tree.set-collection-color"), Some(false));
            let asked = decided(plan(&context_of("tree.set-collection-color", state), &Answers::new()));
            assert_eq!(question_of(&asked)["title"], "Color of orders");
        }
    }
}
