//! Ported from `src/features/monitor/create-suggested-index.ts`
//! Feature: monitor.create-suggested-index
//!
//! Creates on the collection the index that would serve a slow query, after saying what building it costs:
//! `db.getSiblingDB("shop").orders.createIndex({ status: 1, createdAt: -1 })`, with no options, so that the server
//! names it. Started with `{ connection, namespace, keys, view, reread }`: the group's namespace, its suggestion as a
//! key document (`monitor.group-slow-queries`), whether the collection is a view, and the arguments of the read of
//! the slow operations to send again once it ran. It reads the indexes of the collection first (`index.list`, built
//! in M22: its result is read here as a list of index documents with `name` and `key`, or an object with `indexes`),
//! to refuse when one has the same keys in the same order. Ported from Mongoster's `src/monitor.ts › createIndex`.

use super::parts::ejson::{is_record, list_of, record_of, text_of};
use super::parts::requests::{CollectionCall, WRITE_TIME_LIMIT_MS, collection_call, mongo_step, split_namespace};
use super::text;
use super::types::{
    IndexKey, MonitorConnection, default_index_name, index_key_document, index_key_of, index_key_text, is_on,
    is_same_key, required_connection, start_args, text_arg,
};
use datardo_shared::feature::{
    After, Answers, Context, Danger, Decided, Failure, Level, OperationFeature, Outcome, Plan, Step, Undo, need_read,
    refuse, run,
};
use datardo_shared::ids::FeatureId;
use datardo_shared::json::Json;
use datardo_shared::target::Target;
use serde_json::json;

/// An index the collection already has, by its name and its keys.
#[derive(Clone, PartialEq, Debug)]
pub struct ExistingIndex {
    /// Its name.
    pub name: String,
    /// Its keys.
    pub key: IndexKey,
}

/// The indexes of the read of `index.list`: a list of index documents, or an object with `indexes`.
#[must_use]
pub fn existing_indexes(read: Option<&Json>) -> Vec<ExistingIndex> {
    let list = match read {
        Some(Json::Array(items)) => items.as_slice(),
        _ => list_of(record_of(read).and_then(|record| record.get("indexes"))),
    };
    list.iter()
        .filter_map(|each| {
            let record = record_of(each)?;
            let name = text_of(record.get("name"))?;
            let key = record.get("key").filter(|key| is_record(*key))?;
            Some(ExistingIndex { name: name.to_owned(), key: index_key_of(key) })
        })
        .collect()
}

fn after_create(connection: &MonitorConnection, name: &str, namespace: &str, reread: &Json) -> Vec<After> {
    let mut after = vec![
        After::Notify {
            level: Level::Success,
            text: text::slow::create_suggested::created(name, namespace),
            actions: None,
            details: None,
            element: None,
        },
        After::Refresh { connection: Some(connection.id.clone()) },
    ];
    if is_record(reread) {
        after.push(After::Start {
            feature: FeatureId::from("monitor.read-slow-queries"),
            target: Target::Connection { connection: connection.id.clone() },
            args: Some(reread.clone()),
        });
    }
    after
}

/// What a failure says: *Index not created: <the server's message>*.
#[must_use]
pub fn failure_text(message: &str) -> String {
    text::slow::create_suggested::not_created(message)
}

/// Feature: monitor.create-suggested-index — refused on a read-only connection, on a view and when it exists.
///
/// # Errors
/// When it is started without a connection, or without a namespace with the keys of a suggestion.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let args = Json::Object(start_args(answers));
    let connection = required_connection(context, &args)?;
    let namespace = text_arg(&args, "namespace").unwrap_or_default();
    let keys = index_key_of(args.get("keys").unwrap_or(&Json::Null));
    if connection.read_only {
        return Ok(refuse("monitor.create-suggested-index/read-only", text::read_only(&connection.name)));
    }
    if is_on(&args, "view") {
        return Ok(refuse("monitor.create-suggested-index/view", text::slow::create_suggested::view(namespace)));
    }
    let (database, collection) = split_namespace(namespace);
    if keys.is_empty() || collection.is_empty() {
        return Err(Failure::new(
            "monitor.create-suggested-index is started on a namespace with the keys of a suggestion.",
        ));
    }
    if !answers.contains_key("indexes") {
        return Ok(need_read(
            "indexes",
            "index.list",
            json!({ "connection": connection.id, "database": database, "collection": collection }),
        ));
    }
    let shown = index_key_text(&keys);
    if let Some(same) =
        existing_indexes(answers.get("indexes")).into_iter().find(|index| is_same_key(&index.key, &keys))
    {
        return Ok(refuse(
            "monitor.create-suggested-index/exists",
            text::slow::create_suggested::exists(namespace, &same.name, &shown),
        ));
    }
    let request = collection_call(CollectionCall {
        database,
        collection,
        method: "createIndex".to_owned(),
        arguments: vec![index_key_document(&keys)],
        limit: None,
        time_limit_ms: Some(WRITE_TIME_LIMIT_MS),
    });
    let words_question = text::slow::create_suggested::question(&shown, namespace);
    let reread = args.get("reread").unwrap_or(&Json::Null);
    Ok(run(Plan {
        title: text::slow::create_suggested::title(&shown, namespace),
        steps: vec![Step::Engine(mongo_step(&connection.id, request, true))],
        danger: Danger::Confirm {
            text: format!("{words_question}\n{}", text::slow::create_suggested::WARNING),
            button: text::slow::create_suggested::BUTTON.to_owned(),
        },
        touches: None,
        undo: Undo::Cannot { cannot: text::slow::create_suggested::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: after_create(&connection, &default_index_name(&keys), namespace, reread),
    }))
}

/// Feature: monitor.create-suggested-index.
pub const CREATE_SUGGESTED_INDEX: OperationFeature = OperationFeature { id: "monitor.create-suggested-index", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod monitor_create_suggested_index {
        use super::super::*;
        use crate::connection::testing::{assert_json, assert_match};
        use crate::monitor::testing::{
            context_of, context_on, int, local, monitor_state, plan_of, production, started_with,
        };

        fn context() -> Context {
            context_of("monitor.create-suggested-index")
        }

        fn keys() -> Json {
            json!({ "status": int(1), "createdAt": int(-1) })
        }

        fn reread() -> Json {
            json!({ "connection": local().saved.id, "source": "profiler", "database": "shop" })
        }

        fn args() -> Json {
            json!({ "connection": local().saved.id, "namespace": "shop.orders", "keys": keys(), "view": false,
                "reread": reread() })
        }

        fn with_indexes(indexes: Json) -> Answers {
            let mut answers = started_with(args());
            answers.insert("indexes".to_owned(), indexes);
            answers
        }

        #[test]
        fn reads_the_indexes_of_the_collection_first() {
            assert_json(
                &plan(&context(), &started_with(args())).unwrap(),
                &json!({ "kind": "read", "need": { "key": "indexes", "read": "index.list",
                    "args": { "connection": local().saved.id, "database": "shop", "collection": "orders" } } }),
            );
        }

        #[test]
        fn shows_the_confirmation_with_the_step_and_the_button_create_index() {
            let shown = plan_of(plan(&context(), &with_indexes(json!([{ "name": "_id_", "key": { "_id": int(1) } }]))));
            assert_eq!(shown.title, "Create the index { status: 1, createdAt: -1 } on shop.orders");
            let texts: Vec<&str> = shown.steps.iter().map(Step::text).collect();
            assert_eq!(texts, vec!["db.getSiblingDB(\"shop\").orders.createIndex({ status: 1, createdAt: -1 })"]);
            assert_json(
                &shown.danger,
                &json!({ "kind": "confirm",
                    "text": "Create the index { status: 1, createdAt: -1 } on shop.orders?\nBuilding an index reads the whole collection: on a large collection it takes time and loads the server. Every write then also updates the index.",
                    "button": "Create index" }),
            );
            assert_json(
                &shown.undo,
                &json!({ "cannot": "An index is not a document. Dropping the index in the Indexes section removes it." }),
            );
        }

        #[test]
        fn says_created_the_index_status_1_created_at_1_on_shop_orders_and_reads_the_slow_operations_again() {
            let shown = plan_of(plan(&context(), &with_indexes(json!([]))));
            assert_eq!(shown.after.len(), 3);
            assert_json(
                &shown.after[0],
                &json!({ "kind": "notify", "level": "success",
                    "text": "Created the index status_1_createdAt_-1 on shop.orders." }),
            );
            assert_json(&shown.after[1], &json!({ "kind": "refresh", "connection": local().saved.id }));
            assert_match(
                &shown.after[2],
                &json!({ "kind": "start", "feature": "monitor.read-slow-queries", "args": reread() }),
            );
        }

        #[test]
        fn refuses_when_the_collection_already_has_the_index_under_the_name_by_status() {
            assert_json(
                &plan(&context(), &with_indexes(json!([{ "name": "byStatus", "key": keys() }]))).unwrap(),
                &json!({ "kind": "refuse", "code": "monitor.create-suggested-index/exists",
                    "message": "shop.orders already has the index byStatus on { status: 1, createdAt: -1 }." }),
            );
        }

        #[test]
        fn offers_the_creation_beside_created_at_1_status_1_another_index() {
            let other = json!({ "name": "byDate", "key": { "createdAt": int(-1), "status": int(1) } });
            assert!(matches!(plan(&context(), &with_indexes(json!([other]))).unwrap(), Outcome::Run { .. }));
        }

        #[test]
        fn refuses_on_a_read_only_connection_and_on_a_view() {
            let mut read_only_args = args();
            read_only_args["connection"] = json!(production().saved.id);
            let read_only = plan(
                &context_on("monitor.create-suggested-index", &production(), monitor_state()),
                &started_with(read_only_args),
            );
            assert_json(
                &read_only.unwrap(),
                &json!({ "kind": "refuse", "code": "monitor.create-suggested-index/read-only",
                    "message": "The connection Production is read-only." }),
            );
            let mut view_args = args();
            view_args["view"] = json!(true);
            assert_match(
                &plan(&context(), &started_with(view_args)).unwrap(),
                &json!({ "kind": "refuse", "code": "monitor.create-suggested-index/view" }),
            );
        }

        #[test]
        fn says_index_not_created_with_the_server_s_message() {
            assert_eq!(failure_text("index build aborted"), "Index not created: index build aborted");
        }
    }
}
