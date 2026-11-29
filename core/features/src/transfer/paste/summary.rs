//! The message that ends a paste or a move between connections (`transfer.paste`, `transfer.move`): what the runner
//! counted of its fed steps and of its groups (`FedTotals`).

use super::text;
use crate::transfer::ends::totals::{seconds_of, sentences, summed};
use crate::transfer::text::copy_text;
use datardo_shared::engine_request::{EngineRequest, MongoRequest};
use datardo_shared::feature::{After, Context, EngineStep, Level, NotificationAction, Plan, Step};
use datardo_shared::feed::{FedEnd, FedTotals};
use datardo_shared::ids::FeatureId;
use datardo_shared::state::connections::saved_connection;
use datardo_shared::target::Target;
use serde_json::json;
use std::collections::BTreeSet;

fn mongo(step: &Step) -> Option<(&EngineStep, &MongoRequest)> {
    match step {
        Step::Engine(step) => match &step.request {
            EngineRequest::Mongodb(request) => Some((step, request)),
            EngineRequest::Redis(_) => None,
        },
        _ => None,
    }
}

/// The database a collection is renamed to by `renameCollection`.
fn renamed_to(request: &MongoRequest) -> Option<&str> {
    let to = request.arguments.first()?.get("to")?.as_str()?;
    (request.method == "runCommand").then(|| to.split_once('.').map_or(to, |(database, _)| database))
}

/// The documents of a plan the server renames, which the runner does not count: those its confirmation counted.
fn documents_of(plan: &Plan, inserted: u64) -> f64 {
    let renames = plan.steps.iter().filter_map(mongo).any(|(_, request)| renamed_to(request).is_some());
    let touched =
        plan.touches.as_deref().and_then(|touches| touches.split(' ').next()).map(|count| count.replace(',', ""));
    match touched.and_then(|count| count.parse::<f64>().ok()) {
        Some(count) if renames => count,
        #[allow(clippy::cast_precision_loss)]
        _ => inserted as f64,
    }
}

/// The databases a renamed database goes from and to, as its app step says them.
fn renamed_database(plan: &Plan) -> Option<(String, String)> {
    plan.steps.iter().find_map(|step| match step {
        Step::App(step) if step.action == "transfer.move-database-kept" => {
            Some((step.args["from"]["database"].as_str()?.to_owned(), step.args["to"]["database"].as_str()?.to_owned()))
        }
        _ => None,
    })
}

fn is_view_creation(request: &MongoRequest) -> bool {
    request.method == "createCollection"
        && request.arguments.get(1).is_some_and(|options| options.get("viewOn").is_some())
}

/// What was pasted: the groups of collections and of views that did not fail, by their names.
struct Pasted<'a> {
    collections: BTreeSet<&'a str>,
    views: BTreeSet<&'a str>,
    on: Option<(&'a EngineStep, &'a MongoRequest)>,
}

fn pasted<'a>(plan: &'a Plan, totals: &FedTotals) -> Pasted<'a> {
    let failed: BTreeSet<&str> = totals.failed_groups.iter().map(|each| each.group.as_str()).collect();
    let mut collections = BTreeSet::new();
    let mut views = BTreeSet::new();
    let mut on = None;
    for (step, request) in plan.steps.iter().filter_map(mongo) {
        let Some(group) = step.group.as_deref().filter(|group| !failed.contains(group)) else {
            continue;
        };
        if request.method != "drop" {
            on = on.or(Some((step, request)));
        }
        if step.fed.is_some() || renamed_to(request).is_some() {
            collections.insert(group);
        } else if is_view_creation(request) {
            views.insert(group);
        }
    }
    Pasted { collections, views, on }
}

/// Where the source of a group of a move is: the database of the drop that ends its copy, or the one its rename names.
fn source_of(context: &Context, plan: &Plan, group: &str) -> Option<String> {
    let steps = plan.steps.iter().filter_map(mongo).filter(|(step, _)| step.group.as_deref() == Some(group));
    let (step, database) = steps.into_iter().find_map(|(step, request)| match request.method.as_str() {
        "drop" if step.fed.is_none() => Some((step, request.database.clone())),
        "runCommand" => {
            let from = request.arguments.first()?.get("renameCollection")?.as_str()?;
            Some((step, from.split_once('.')?.0.to_owned()))
        }
        _ => None,
    })?;
    let name = saved_connection(&context.state.connections, &step.connection)
        .map_or_else(|| step.connection.as_str().to_owned(), |saved| saved.saved.name.clone());
    Some(format!("{name} › {database}"))
}

fn open_action(step: &EngineStep, request: &MongoRequest, collection: &str) -> NotificationAction {
    let (connection, database) = (&step.connection, &request.database);
    NotificationAction {
        label: text::OPEN.to_owned(),
        element: None,
        feature: FeatureId::from("tab.open"),
        target: Target::Collection {
            connection: connection.clone(),
            database: database.clone(),
            collection: collection.to_owned(),
        },
        args: Some(json!({
            "shows": { "kind": "collection", "connection": connection, "database": database, "collection": collection },
        })),
    }
}

fn notify(level: Level, text: String, actions: Option<Vec<NotificationAction>>) -> After {
    After::Notify { level, text, actions, details: None, element: None }
}

/// The sentences after the first: the groups that failed, the documents skipped or failed, the indexes not created,
/// the undo history.
fn more_of(context: &Context, plan: &Plan, totals: &FedTotals, verb: &str) -> Vec<String> {
    let all = summed(totals);
    let mut more: Vec<String> = totals
        .failed_groups
        .iter()
        .map(|each| match source_of(context, plan, &each.group).filter(|_| verb == text::MOVED) {
            Some(place) => text::move_text::stays(&each.group, &place, &each.error),
            None => text::failed_group(&each.group, &each.error),
        })
        .collect();
    if all.duplicates > 0 {
        more.push(copy_text::skipped(all.duplicates as f64));
    }
    if all.failed > 0 {
        more.push(copy_text::failed_some(all.failed as f64, all.first_other_error.as_deref().unwrap_or_default()));
    }
    more.extend(
        totals
            .indexes
            .failed
            .iter()
            .map(|each| copy_text::index_not_created(&format!("{} on {}: {}", each.index, each.on, each.error))),
    );
    if let Some(why) = &totals.not_recorded {
        more.push(copy_text::overflow(why));
    }
    if totals.recorded > 1 {
        more.push(text::EACH_UNDONE.to_owned());
    }
    more
}

/// The message that ends a paste (`verb` *Pasted*) or a move (*Moved*).
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn paste_summary(context: &Context, plan: &Plan, totals: &FedTotals, verb: &str) -> Vec<After> {
    let pasted = pasted(plan, totals);
    let first = plan.steps.iter().find_map(mongo);
    let Some((step, request)) = pasted.on.or(first) else {
        return Vec::new();
    };
    let name = saved_connection(&context.state.connections, &step.connection)
        .map_or_else(|| step.connection.as_str().to_owned(), |saved| saved.saved.name.clone());
    let place = format!("{name} › {}", renamed_to(request).unwrap_or(&request.database));
    let all = summed(totals);
    let refresh = After::Refresh { connection: Some(step.connection.clone()) };
    match totals.ended {
        FedEnd::Cancelled => {
            return vec![refresh, notify(Level::Info, text::cancelled(all.inserted as f64, &place), None)];
        }
        FedEnd::Failed => {
            let error = totals.error.as_deref().unwrap_or_default();
            return vec![refresh, notify(Level::Error, text::failed(error), None)];
        }
        FedEnd::Done => {}
    }
    let counts = (pasted.collections.len() as f64, documents_of(plan, all.inserted), pasted.views.len() as f64);
    let done = match renamed_database(plan).filter(|_| verb == text::RENAMED) {
        Some((from, to)) => text::renamed(&from, &to, counts, &seconds_of(totals)),
        None => text::pasted(verb, counts.0, counts.1, counts.2, &place, &seconds_of(totals)),
    };
    let more = more_of(context, plan, totals, verb);
    let warns = all.failed > 0
        || !totals.failed_groups.is_empty()
        || !totals.indexes.failed.is_empty()
        || totals.not_recorded.is_some();
    let one: Vec<&str> = pasted.collections.iter().chain(pasted.views.iter()).copied().collect();
    let actions = match one.as_slice() {
        [only] => Some(vec![open_action(step, request, only)]),
        _ => None,
    };
    vec![notify(if warns { Level::Warning } else { Level::Success }, sentences(&done, &more), actions)]
}
