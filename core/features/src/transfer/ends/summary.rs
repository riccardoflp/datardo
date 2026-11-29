//! Ported from `src/features/transfer/ends/summary.ts`
//! The messages that end a copy, an import and a generation, done, cancelled or failed, from what the runner counted of
//! their fed steps (`FedTotals`), as their cards write them; and the one of a restore (`backup.restore`). The runner asks
//! for them through its port `fedSummary`, which the application gives with [`fed_summary`].

use super::totals::{seconds_of, sentences, summed};
use crate::backup::restoring::summary::restore_summary;
use crate::transfer::paste::summary::paste_summary;
use crate::transfer::paste::text as paste_text;
use crate::transfer::text::{InsertTotals, copy_text, generate_text, import_text};
use datardo_shared::engine_request::{EngineRequest, MongoRequest};
use datardo_shared::feature::{After, Context, EngineStep, Level, NotificationAction, Plan, Step};
use datardo_shared::feed::{FedEnd, FedTotals};
use datardo_shared::ids::{ConnectionId, FeatureId};
use datardo_shared::state::connections::saved_connection;
use datardo_shared::target::Target;
use serde_json::json;

/// The first fed step of a plan, and where it writes. A fed step always writes to MongoDB.
fn fed_of(plan: &Plan) -> Option<(&EngineStep, &MongoRequest)> {
    plan.steps.iter().find_map(|step| match step {
        Step::Engine(step) if step.fed.is_some() => match &step.request {
            EngineRequest::Mongodb(request) => Some((step, request)),
            EngineRequest::Redis(_) => None,
        },
        _ => None,
    })
}

fn connection_name_of(context: &Context, connection: &ConnectionId) -> String {
    saved_connection(&context.state.connections, connection)
        .map_or_else(|| connection.as_str().to_owned(), |saved| saved.saved.name.clone())
}

fn notify(level: Level, text: String, actions: Option<Vec<NotificationAction>>) -> After {
    After::Notify { level, text, actions, details: None, element: None }
}

/// **Open**: the collection, in a collection tab (`tab.open`).
fn open_action(label: &str, connection: &ConnectionId, database: &str, collection: &str) -> NotificationAction {
    NotificationAction {
        label: label.to_owned(),
        element: None,
        feature: FeatureId::from("tab.open"),
        target: Target::Collection {
            connection: connection.clone(),
            database: database.to_owned(),
            collection: collection.to_owned(),
        },
        args: Some(json!({
            "shows": { "kind": "collection", "connection": connection, "database": database, "collection": collection },
        })),
    }
}

/// The open pages and the tree read again once something was written, also when the plan stopped.
fn refreshed(connection: &ConnectionId, totals: &FedTotals, inserted: u64) -> Vec<After> {
    if totals.ended != FedEnd::Done && inserted > 0 {
        vec![After::Refresh { connection: Some(connection.clone()) }]
    } else {
        Vec::new()
    }
}

/// The total the step's progress counts to, else the documents read.
#[allow(clippy::cast_precision_loss)]
fn total_of(step: &EngineStep, read: u64) -> f64 {
    step.fed.as_ref().and_then(|fed| fed.work.as_ref()).and_then(|work| work.total).unwrap_or(read) as f64
}

/// `transfer.copy-collection`: *Copied …*, *Copy cancelled after …*, *Copy failed: …*.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn copy_summary(context: &Context, plan: &Plan, totals: &FedTotals) -> Vec<After> {
    let Some((step, request)) = fed_of(plan) else {
        return Vec::new();
    };
    let collection = request.collection.as_deref().unwrap_or_default();
    let destination = format!("{} › {}.{collection}", connection_name_of(context, &step.connection), request.database);
    let all = summed(totals);
    let mut refresh = refreshed(&step.connection, totals, all.inserted);
    if totals.ended == FedEnd::Cancelled {
        let text = copy_text::cancelled(all.inserted as f64, total_of(step, all.read), &destination);
        refresh.push(notify(Level::Info, text, None));
        return refresh;
    }
    if totals.ended == FedEnd::Failed {
        refresh.push(notify(Level::Error, copy_text::failed(totals.error.as_deref().unwrap_or_default()), None));
        return refresh;
    }
    let failed_indexes: Vec<String> = totals
        .indexes
        .failed
        .iter()
        .map(|each| copy_text::index_not_created(&format!("{}: {}", each.index, each.error)))
        .collect();
    let mut more = Vec::new();
    if all.duplicates > 0 {
        more.push(copy_text::skipped(all.duplicates as f64));
    }
    if all.failed > 0 {
        more.push(copy_text::failed_some(all.failed as f64, all.first_other_error.as_deref().unwrap_or_default()));
    }
    more.extend(failed_indexes.iter().cloned());
    if let Some(why) = &totals.not_recorded {
        more.push(copy_text::overflow(why));
    }
    let done = copy_text::done(
        &InsertTotals {
            inserted: all.inserted as f64,
            total: all.read as f64,
            skipped: all.duplicates as f64,
            failed: all.failed as f64,
            first_error: None,
            indexes: totals.indexes.created as f64,
            index_errors: failed_indexes.clone(),
            overflow: None,
        },
        &destination,
        &seconds_of(totals),
    );
    let warns = all.failed > 0 || !failed_indexes.is_empty() || totals.not_recorded.is_some();
    vec![notify(
        if warns { Level::Warning } else { Level::Success },
        sentences(&done, &more),
        Some(vec![open_action(copy_text::OPEN, &step.connection, &request.database, collection)]),
    )]
}

/// `transfer.import`: *Imported \<i\> of \<n\> documents into \<collection\>.*, a warning with what failed.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn import_summary(_context: &Context, plan: &Plan, totals: &FedTotals) -> Vec<After> {
    let Some((step, request)) = fed_of(plan) else {
        return Vec::new();
    };
    let all = summed(totals);
    let mut refresh = refreshed(&step.connection, totals, all.inserted);
    if totals.ended == FedEnd::Failed {
        refresh.push(notify(Level::Error, import_text::failed(totals.error.as_deref().unwrap_or_default()), None));
        return refresh;
    }
    let total = total_of(step, all.read);
    let done = import_text::done(all.inserted as f64, total, request.collection.as_deref().unwrap_or_default());
    let refused = all.duplicates + all.failed;
    let more = if refused > 0 {
        vec![import_text::failed_some(refused as f64, all.first_error.as_deref().unwrap_or_default())]
    } else {
        Vec::new()
    };
    let level = if refused > 0 {
        Level::Warning
    } else if totals.ended == FedEnd::Cancelled {
        Level::Info
    } else {
        Level::Success
    };
    refresh.push(notify(level, sentences(&done, &more), None));
    refresh
}

/// `transfer.generate`: *Inserted \<i\> generated documents into \<destination\> in \<s\> s.*, with **Open**.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn generate_summary(context: &Context, plan: &Plan, totals: &FedTotals) -> Vec<After> {
    let Some((step, request)) = fed_of(plan) else {
        return Vec::new();
    };
    let collection = request.collection.as_deref().unwrap_or_default();
    let same = matches!(
        &context.target,
        Target::Collection { connection, database, collection: target }
            if *connection == step.connection && *database == request.database && target == collection
    );
    let destination = if same {
        format!("{}.{collection}", request.database)
    } else {
        format!("{} › {}.{collection}", connection_name_of(context, &step.connection), request.database)
    };
    let all = summed(totals);
    let mut refresh = refreshed(&step.connection, totals, all.inserted);
    if totals.ended == FedEnd::Cancelled {
        let text = generate_text::cancelled(all.inserted as f64, total_of(step, all.read), &destination);
        refresh.push(notify(Level::Info, text, None));
        return refresh;
    }
    if totals.ended == FedEnd::Failed {
        let text = generate_text::failed(all.inserted as f64, totals.error.as_deref().unwrap_or_default());
        refresh.push(notify(Level::Error, text, None));
        return refresh;
    }
    let refused = all.duplicates + all.failed;
    let done = generate_text::done(all.inserted as f64, &destination, &seconds_of(totals));
    let more = if refused > 0 {
        vec![generate_text::failed_some(refused as f64, all.first_error.as_deref().unwrap_or_default())]
    } else {
        Vec::new()
    };
    vec![notify(
        if refused > 0 { Level::Warning } else { Level::Success },
        sentences(&done, &more),
        Some(vec![open_action(generate_text::OPEN, &step.connection, &request.database, collection)]),
    )]
}

/// The message that ends a plan with fed steps, by the feature that made it; none for another feature.
#[must_use]
pub fn fed_summary(context: &Context, plan: &Plan, totals: &FedTotals) -> Option<Vec<After>> {
    match context.feature.as_str() {
        "transfer.copy-collection" => Some(copy_summary(context, plan, totals)),
        "transfer.import" => Some(import_summary(context, plan, totals)),
        "transfer.generate" => Some(generate_summary(context, plan, totals)),
        "backup.restore" => Some(restore_summary(context, plan, totals)),
        "transfer.paste" => Some(paste_summary(context, plan, totals, paste_text::PASTED)),
        "transfer.move" => Some(paste_summary(context, plan, totals, paste_text::MOVED)),
        "manage.rename-database" => Some(paste_summary(context, plan, totals, paste_text::RENAMED)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transfer::testing::{context_on, default_state, orders_on};
    use crate::transfer::types::{Fed, FedMethod, Namespace, fed_step};
    use datardo_shared::feature::{NO_DANGER, Undo};
    use datardo_shared::feed::{DocumentsFeed, FedWork};
    use datardo_shared::json::{Json, JsonObject, to_json};
    use std::sync::OnceLock;

    /// The fixture of `scripts/fixtures/transfer-summary.ts`: what the TypeScript said for each call.
    fn fixture() -> &'static Json {
        static FIXTURE: OnceLock<Json> = OnceLock::new();
        FIXTURE.get_or_init(|| {
            serde_json::from_str(include_str!("../../../tests/fixtures/transfer/summary.json"))
                .unwrap_or_else(|error| panic!("the fixture is JSON: {error}"))
        })
    }

    /// A plan of one fed step into `shop.<collection>` of a connection, its progress counting to `total` when given.
    fn plan_into(into: &Json) -> Plan {
        let on = Namespace {
            connection: ConnectionId::from(into["connection"].as_str().unwrap()),
            database: "shop".to_owned(),
            collection: into["collection"].as_str().unwrap().to_owned(),
        };
        let mut options = JsonObject::new();
        options.insert("ordered".to_owned(), Json::Bool(false));
        let fed = Fed {
            method: FedMethod::InsertMany,
            options,
            from: "documents".to_owned(),
            feed: DocumentsFeed::Documents { documents: Vec::new() },
        };
        let total = into["total"].as_u64();
        let work =
            FedWork { title: "Working".to_owned(), total, unit: total.map(|_| "documents".to_owned()), before: None };
        let target = orders_on(&crate::transfer::testing::local());
        Plan {
            title: "Plan".to_owned(),
            steps: vec![Step::Engine(fed_step(&on, fed, &target, Some(work)))],
            danger: NO_DANGER,
            touches: None,
            undo: Undo::Cannot { cannot: String::new() },
            publishes: false,
            after: Vec::new(),
        }
    }

    /// The messages of a call of the fixture, checked against what the TypeScript said.
    fn summary(name: &str) -> Option<Vec<After>> {
        let call = &fixture()[name];
        assert!(call.is_object(), "no call {name}");
        let target: Target = serde_json::from_value(call["target"].clone()).unwrap();
        let totals: FedTotals = serde_json::from_value(call["totals"].clone()).unwrap();
        let context = context_on(target, call["feature"].as_str().unwrap(), default_state());
        let after = fed_summary(&context, &plan_into(&call["into"]), &totals);
        assert_eq!(to_json(&after), call["after"], "{name}");
        after
    }

    /// The notification of the messages.
    fn notice(after: Option<Vec<After>>) -> Json {
        to_json(&after.unwrap_or_default())
            .as_array()
            .unwrap()
            .iter()
            .find(|each| each["kind"] == "notify")
            .unwrap()
            .clone()
    }

    fn text_of(notice: &Json) -> &str {
        notice["text"].as_str().unwrap()
    }

    mod transfer_copy_collection {
        use super::*;

        #[test]
        fn ends_with_copied_into_the_destination_the_indexes_created_and_open() {
            let done = notice(summary("copy-done"));
            assert_eq!(done["level"], "success");
            assert!(text_of(&done).contains("Staging › shop.orders"));
            assert_eq!(done["actions"][0]["feature"], "tab.open");
            assert_eq!(done["actions"][0]["args"]["shows"]["kind"], "collection");
        }

        #[test]
        fn warns_of_documents_and_indexes_that_failed_and_of_a_copy_too_large_for_the_undo_history() {
            let warned = notice(summary("copy-warned"));
            assert_eq!(warned["level"], "warning");
            assert!(text_of(&warned).contains("at_1: bad key"));
            assert!(text_of(&warned).contains("too big"));
        }

        #[test]
        fn says_how_far_a_cancelled_copy_went_and_reads_the_destination_again() {
            let after = summary("copy-cancelled");
            assert_eq!(to_json(&after)[0], serde_json::json!({ "kind": "refresh", "connection": "c-staging" }));
            let notice = notice(after);
            assert_eq!(notice["level"], "info");
            assert!(text_of(&notice).contains("400"));
            assert!(text_of(&notice).contains("1,000"));
        }
    }

    mod transfer_import {
        use super::*;

        #[test]
        fn says_imported_i_of_n_documents_a_warning_with_the_first_error_when_some_were_refused() {
            assert_eq!(notice(summary("import-done"))["level"], "success");
            let warned = notice(summary("import-warned"));
            assert_eq!(warned["level"], "warning");
            assert!(text_of(&warned).contains("E11000 duplicate key"));
        }

        #[test]
        fn says_the_error_of_an_import_that_failed() {
            let failed = notice(summary("import-failed"));
            assert_eq!(failed["level"], "error");
            assert!(text_of(&failed).contains("not primary"));
        }
    }

    mod transfer_generate {
        use super::*;

        #[test]
        fn names_the_collection_alone_when_the_documents_go_into_the_source_its_connection_otherwise() {
            let here = notice(summary("generate-here"));
            assert!(text_of(&here).contains("shop.orders"));
            assert!(!text_of(&here).contains('›'));
            let there = notice(summary("generate-there"));
            assert!(text_of(&there).contains("Staging › shop.orders"));
            assert_eq!(there["actions"][0]["feature"], "tab.open");
        }

        #[test]
        fn says_how_many_were_inserted_before_a_failure() {
            let failed = notice(summary("generate-failed"));
            assert_eq!(failed["level"], "error");
            assert!(text_of(&failed).contains("300"));
            assert!(text_of(&failed).contains("disk full"));
        }
    }

    mod backup_restore {
        use super::*;

        #[test]
        fn ends_with_the_documents_restored_into_the_connection_and_reads_it_again_when_cancelled() {
            let done = notice(summary("restore-done"));
            assert_eq!(done["level"], "success");
            assert!(text_of(&done).contains("Local"));
            let cancelled = summary("restore-cancelled");
            assert_eq!(to_json(&cancelled)[0], serde_json::json!({ "kind": "refresh", "connection": "c-local" }));
            assert_eq!(notice(cancelled)["level"], "info");
        }

        #[test]
        fn warns_of_the_documents_skipped_and_failed_and_says_that_each_collection_is_undone_apart() {
            let warned = notice(summary("restore-warned"));
            assert_eq!(warned["level"], "warning");
            assert!(text_of(&warned).contains("validation failed"));
        }

        #[test]
        fn gives_no_message_of_its_own_for_another_feature() {
            assert!(summary("other").is_none());
        }
    }

    // The calls of the fixture no test of `test/unit/transfer/summary.test.ts` makes: a copy that failed, an import
    // cancelled, a generation refused or cancelled.
    #[test]
    fn says_what_the_typescript_says_at_the_other_ends() {
        for name in ["copy-failed", "import-cancelled", "generate-refused", "generate-cancelled"] {
            assert!(summary(name).is_some(), "{name}");
        }
    }
}
