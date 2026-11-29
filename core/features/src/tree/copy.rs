//! Ported from Mongoster 0.12.0, `src/paste.ts › TreeClipboard.copy`
//! Feature: tree.copy
//!
//! Takes the selected databases, collections, views or GridFS buckets to the tree clipboard, to paste them elsewhere,
//! on the same connection or on another (`transfer.paste`). Started from the tree with `{ connection, nodes: [{
//! database, collection?, view?, bucket? }] }`. The tree clipboard is kept until Datardo quits, in the runner's
//! remembered values under [`TREE_CLIPBOARD`]; the clipboard of connections is apart (`connection.copy`).

use super::paste_plan::{CopiedNode, Holds, NotTogether, TreeClipboard, clipboard_of};
use super::types::{arg, is_object};
use crate::connection::types::app_step;
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{
    After, Answers, Context, Decided, Level, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, args_of, refuse,
    run,
};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, to_json};
use datardo_shared::state::AppState;
use datardo_shared::state::connections::saved_connection;
use serde_json::json;

/// The key the tree clipboard is remembered under, in `state.runner.remembered`.
pub const TREE_CLIPBOARD: &str = "tree.copy";

/// The action of the app that puts a value on the tree clipboard (`{ clipboard }`), or empties it (`{ if }`, only while
/// it still holds that value).
pub const PUT_ACTION: &str = "tree.put-on-clipboard";

/// The action of the app that empties the tree clipboard, when it still holds the value given (`{ if }`).
pub const EMPTY_ACTION: &str = "tree.empty-clipboard";

/// What the tree clipboard holds now, if anything.
#[must_use]
pub fn tree_clipboard(state: &AppState) -> Option<TreeClipboard> {
    let held = state.runner.remembered.get(TREE_CLIPBOARD)?;
    serde_json::from_value(held.clone()).ok()
}

/// The app step that empties the tree clipboard after the **Paste** that moved what it held (`tree.cut`).
#[must_use]
pub fn empty_step(held: &TreeClipboard) -> Step {
    Step::App(app_step(EMPTY_ACTION, json!({ "if": to_json(held) }), text::EMPTY))
}

/// The nodes of the arguments: `[{ database, collection?, view?, bucket? }]`.
#[must_use]
pub fn nodes_of(value: Option<&Json>) -> Vec<CopiedNode> {
    let named = |each: &Json, name: &str| {
        each.get(name).and_then(Json::as_str).filter(|text| !text.is_empty()).map(str::to_owned)
    };
    value
        .and_then(Json::as_array)
        .into_iter()
        .flatten()
        .filter(|each| is_object(each))
        .filter_map(|each| {
            let database = named(each, "database")?;
            Some(if let Some(bucket) = named(each, "bucket") {
                CopiedNode::Bucket { database, bucket }
            } else if let Some(collection) = named(each, "collection") {
                CopiedNode::Collection { database, collection, view: each.get("view") == Some(&Json::Bool(true)) }
            } else {
                CopiedNode::Database { database }
            })
        })
        .collect()
}

/// The MongoDB connection the nodes are on: `args.connection`, else the target's.
fn connection_of<'a>(context: &'a Context, answers: &Answers) -> Option<&'a ConnectionView> {
    let given = arg(args_of(answers), "connection").and_then(Json::as_str).map(ConnectionId::from);
    let id = given.or_else(|| context.target.connection().cloned())?;
    saved_connection(&context.state.connections, &id).filter(|view| view.saved.engine == EngineName::Mongodb)
}

/// The refusal of nodes that cannot be copied together, by the feature that takes them.
fn refused(feature: &str, why: NotTogether) -> Outcome {
    let (reason, message) = match why {
        NotTogether::NoNode => ("no-node", text::NO_NODE),
        NotTogether::Mixed => ("mixed", text::MIXED),
        NotTogether::SeveralDatabases => ("several-databases", text::SEVERAL_DATABASES),
    };
    let code = match (feature, reason) {
        ("tree.cut", "no-node") => "tree.cut/no-node",
        ("tree.cut", "mixed") => "tree.cut/mixed",
        ("tree.cut", _) => "tree.cut/several-databases",
        (_, "no-node") => "tree.copy/no-node",
        (_, "mixed") => "tree.copy/mixed",
        _ => "tree.copy/several-databases",
    };
    refuse(code, message)
}

fn nothing(title: &str) -> Outcome {
    run(Plan {
        title: title.to_owned(),
        steps: Vec::new(),
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: Vec::new(),
    })
}

/// The plan of **Copy** (`cut: false`) and **Cut** (`cut: true`): the nodes on the tree clipboard, their names on the
/// system's clipboard, and the notification that says what to do next.
#[must_use]
pub fn take(context: &Context, answers: &Answers, cut: bool) -> Outcome {
    let feature = if cut { "tree.cut" } else { "tree.copy" };
    let title = if cut { text::CUT } else { text::COPY };
    let Some(connection) = connection_of(context, answers) else { return nothing(title) };
    let nodes = nodes_of(arg(args_of(answers), "nodes"));
    let clipboard = match clipboard_of(&connection.saved.id, &nodes, cut) {
        Ok(clipboard) => clipboard,
        Err(why) => return refused(feature, why),
    };
    if cut && connection.saved.read_only {
        return refuse("tree.cut/read-only", text::read_only(&connection.saved.name));
    }
    let names = clipboard.names();
    let (put, said) = match &clipboard.holds {
        Holds::Databases { .. } => {
            (text::put_databases(&names, &connection.saved.name, cut), text::databases_taken(names.len(), cut))
        }
        Holds::Collections { database, .. } => (
            text::put_collections(&names, &connection.saved.name, database, cut),
            text::collections_taken(names.len(), cut),
        ),
    };
    let steps = vec![
        Step::App(app_step(PUT_ACTION, json!({ "clipboard": to_json(&clipboard) }), put)),
        Step::App(app_step("nav.copy", json!({ "text": names.join("\n") }), text::copy_names(&names))),
    ];
    run(Plan {
        title: title.to_owned(),
        steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: vec![After::Notify { level: Level::Info, text: said, actions: None, details: None, element: None }],
    })
}

/// Feature: tree.copy — the selected nodes on the tree clipboard, to copy.
///
/// # Errors
/// None: it always decides.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    Ok(take(context, answers, false))
}

/// Feature: tree.copy, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "tree.copy", plan };

/// What **Copy** and **Cut** of the tree say (`tree.copy`, `tree.cut`), word for word as their cards write it.
pub mod text {
    use datardo_shared::text_units::group_thousands;

    /// **Copy**.
    pub const COPY: &str = "Copy";
    /// **Cut**.
    pub const CUT: &str = "Cut";
    /// The title of the command of **Copy**, which Go to does not list.
    pub const COPY_COMMAND: &str = "Copy databases, collections, views or buckets";
    /// The title of the command of **Cut**, which Go to does not list.
    pub const CUT_COMMAND: &str = "Cut databases, collections, views or buckets";
    /// Why neither can be undone.
    pub const CANNOT_UNDO: &str = "The next Copy or Cut replaces it.";
    /// No node to copy.
    pub const NO_NODE: &str = "Select a database or a collection to copy it.";
    /// Databases and collections together.
    pub const MIXED: &str = "Copy only databases or only collections at a time.";
    /// Collections of several databases.
    pub const SEVERAL_DATABASES: &str = "Copy the collections of one database at a time.";
    /// A drag of databases and collections together (`tree.drag`).
    pub const DRAG_MIXED: &str = "Drag only databases or only collections at a time.";
    /// A drag of collections of several databases (`tree.drag`).
    pub const DRAG_SEVERAL_DATABASES: &str = "Drag the collections of one database at a time.";
    /// The step that empties the tree clipboard after a move.
    pub const EMPTY: &str = "empty the tree clipboard";

    /// `The connection Production is read-only: nothing can be moved from it.`
    #[must_use]
    pub fn read_only(connection: &str) -> String {
        format!("The connection {connection} is read-only: nothing can be moved from it.")
    }

    /// `orders`, `orders and people`, `orders, people and items`.
    #[must_use]
    pub fn listed(names: &[String]) -> String {
        match names.split_last() {
            None => String::new(),
            Some((last, [])) => last.clone(),
            Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
        }
    }

    fn to(cut: bool) -> &'static str {
        if cut { "to move" } else { "to copy" }
    }

    /// `put the collections orders and people of Local › shop on the tree clipboard, to copy`.
    #[must_use]
    pub fn put_collections(names: &[String], connection: &str, database: &str, cut: bool) -> String {
        let what = if names.len() == 1 { "collection" } else { "collections" };
        format!("put the {what} {} of {connection} › {database} on the tree clipboard, {}", listed(names), to(cut))
    }

    /// `put the database shop of Local on the tree clipboard, to move`.
    #[must_use]
    pub fn put_databases(names: &[String], connection: &str, cut: bool) -> String {
        let what = if names.len() == 1 { "database" } else { "databases" };
        format!("put the {what} {} of {connection} on the tree clipboard, {}", listed(names), to(cut))
    }

    /// `copy orders, people to the clipboard`.
    #[must_use]
    pub fn copy_names(names: &[String]) -> String {
        format!("copy {} to the clipboard", names.join(", "))
    }

    fn taken(cut: bool) -> &'static str {
        if cut { "cut" } else { "copied" }
    }

    /// `2 collections copied: paste on a database or a connection`.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn collections_taken(count: usize, cut: bool) -> String {
        let what = if count == 1 { "collection" } else { "collections" };
        format!("{} {what} {}: paste on a database or a connection", group_thousands(count as f64), taken(cut))
    }

    /// `1 database copied: paste on a connection`.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn databases_taken(count: usize, cut: bool) -> String {
        let what = if count == 1 { "database" } else { "databases" };
        format!("{} {what} {}: paste on a connection", group_thousands(count as f64), taken(cut))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
pub(crate) mod testing {
    use crate::tree::testing::{context_of, mongo_connection, redis_connection, state_of};
    use datardo_shared::feature::{Answers, Context, Outcome, Plan};
    use datardo_shared::json::{Json, to_json};
    use serde_json::json;

    /// Local and Production (read-only), connected, Local current.
    pub(crate) fn context(feature: &str) -> Context {
        let production = mongo_connection(json!({ "id": "c-prod", "name": "Production", "readOnly": true }));
        let cache = redis_connection(json!({}));
        context_of(feature, state_of(&[mongo_connection(json!({})), production, cache], "connected"))
    }

    /// The answers of a start on nodes of a connection.
    pub(crate) fn on_nodes(connection: &str, nodes: Json) -> Answers {
        json!({ "args": { "connection": connection, "nodes": nodes } }).as_object().cloned().unwrap()
    }

    /// The plan of an outcome.
    pub(crate) fn plan_of(outcome: Outcome) -> Plan {
        let Outcome::Run { plan } = outcome else { panic!("Expected a plan, got {outcome:?}") };
        *plan
    }

    /// The text of the notification that follows a plan.
    pub(crate) fn said(plan: &Plan) -> Json {
        to_json(&plan.after)[0]["text"].clone()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tree_copy {
    use super::testing::{context, on_nodes, plan_of, said};
    use super::*;

    fn copying(connection: &str, nodes: Json) -> Outcome {
        plan(&context("tree.copy"), &on_nodes(connection, nodes)).unwrap()
    }

    #[test]
    fn puts_two_collections_on_the_tree_clipboard_and_their_names_one_per_line_on_the_system_s() {
        let copied = plan_of(copying(
            "c-local",
            json!([{ "database": "shop", "collection": "orders" }, { "database": "shop", "collection": "people" }]),
        ));
        let steps = to_json(&copied.steps);
        assert_eq!(steps[0]["action"], "tree.put-on-clipboard");
        assert_eq!(
            steps[0]["text"],
            "put the collections orders and people of Local › shop on the tree clipboard, to copy"
        );
        assert_eq!(
            steps[0]["args"]["clipboard"],
            json!({ "connection": "c-local", "cut": false, "kind": "collections", "database": "shop",
                    "collections": [{ "name": "orders" }, { "name": "people" }] })
        );
        assert_eq!(
            steps[1],
            json!({ "kind": "app", "text": "copy orders, people to the clipboard", "action": "nav.copy",
                                     "args": { "text": "orders\npeople" } })
        );
        assert_eq!(said(&copied), "2 collections copied: paste on a database or a connection");
    }

    #[test]
    fn says_one_database_copied_paste_on_a_connection() {
        let copied = plan_of(copying("c-local", json!([{ "database": "shop" }])));
        assert_eq!(said(&copied), "1 database copied: paste on a connection");
        assert_eq!(copied.steps[0].text(), "put the database shop of Local on the tree clipboard, to copy");
    }

    #[test]
    fn refuses_a_database_and_a_collection_together_and_keeps_the_clipboard() {
        let outcome =
            copying("c-local", json!([{ "database": "shop" }, { "database": "shop", "collection": "orders" }]));
        assert_eq!(
            to_json(&outcome),
            json!({ "kind": "refuse", "code": "tree.copy/mixed", "message": "Copy only databases or only collections at a time." })
        );
    }

    #[test]
    fn refuses_collections_of_two_databases() {
        let outcome = copying(
            "c-local",
            json!([{ "database": "shop", "collection": "orders" }, { "database": "crm", "collection": "people" }]),
        );
        assert_eq!(to_json(&outcome)["code"], "tree.copy/several-databases");
        assert_eq!(to_json(&outcome)["message"], "Copy the collections of one database at a time.");
        assert_eq!(to_json(&copying("c-local", json!([])))["code"], "tree.copy/no-node");
    }

    #[test]
    fn puts_a_bucket_selected_with_its_files_as_its_two_collections() {
        let copied = plan_of(copying(
            "c-local",
            json!([{ "database": "shop", "bucket": "photos" }, { "database": "shop", "collection": "photos.files" }]),
        ));
        assert_eq!(to_json(&copied.steps)[1]["args"]["text"], "photos.files\nphotos.chunks");
        assert_eq!(said(&copied), "2 collections copied: paste on a database or a connection");
    }

    #[test]
    fn copies_on_a_read_only_connection() {
        let copied = plan_of(copying("c-prod", json!([{ "database": "shop", "collection": "orders" }])));
        assert_eq!(copied.steps.len(), 2);
    }

    #[test]
    fn does_nothing_on_a_redis_connection() {
        let copied = plan_of(copying("c-cache", json!([{ "database": "0" }])));
        assert!(copied.steps.is_empty());
    }

    #[test]
    fn reads_the_tree_clipboard_back_from_the_remembered_values() {
        let copied = plan_of(copying("c-local", json!([{ "database": "shop", "collection": "orders" }])));
        let mut state = (*context("tree.copy").state).clone();
        state.runner.remembered =
            state.runner.remembered.with(TREE_CLIPBOARD, to_json(&copied.steps)[0]["args"]["clipboard"].clone());
        let held = tree_clipboard(&state).unwrap();
        assert_eq!(held.names(), ["orders"]);
        assert!(!held.cut);
    }
}
