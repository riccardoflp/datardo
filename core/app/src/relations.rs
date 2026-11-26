//! Ported from `src/main/relations.ts`
//!
//! What the relation area does in the core (`relation.read`, "The references kept"): the references of each database,
//! kept until Datardo quits, mirrored in the app's state without the sampled values for the tabs, the inspector island
//! and the diagram, and what makes them old or forgets them (an event of the state, or a feature the window started:
//! [`follow_intent`]); the box of an open diagram selected; a diagram tab that closes forgotten.
//!
//! The reads themselves ([`crate::relation_read`]): the background sample of a database whose collection tab shows its
//! documents, found once with a sample of 100; the sample of a Relationship diagram (`relation.sample`), which replaces
//! them; and `relation.detect` for the MCP tool `describe_relations`. Each read shows on the status line as work in
//! progress, with **Cancel**.

use crate::app_reads::{message_of, needed_text, send};
use crate::query::argument;
use crate::relation_read::{ReferencesAsked, ReferencesPorts, TellProgress, read_references};
use crate::services::{Services, spawn};
use crate::stores::lock;
use datardo_features::relation::kept::references::{KeptEvent, KeptPlace, KeptReferences, kept_after, needs_reading};
use datardo_features::relation::read::BACKGROUND_SAMPLE;
use datardo_features::relation::text::{diagram as diagram_text, follow as follow_text};
use datardo_features::relation::types::{ReferenceGraph, RelationKind};
use datardo_features::settings::read::setting;
use datardo_features::settings::types::SettingValue;
use datardo_runner::Thrown;
use datardo_runner::ports::{CancellationToken, StateHolder};
use datardo_runner::work::WorkStart;
use datardo_shared::bridge::{Intent, IntentResult};
use datardo_shared::connection::ConnectionStateName;
use datardo_shared::ids::{ConnectionId, TabId};
use datardo_shared::json::{Json, JsonObject, to_json};
use datardo_shared::state::AppEvent;
use datardo_shared::state::connections::ConnectionsEvent;
use datardo_shared::state::relation::RelationStateEvent;
use datardo_shared::state::runner::{LogKind, WorkChange};
use datardo_shared::state::tabs::{TabShows, TabsEvent};
use datardo_shared::target::Target;
use serde_json::json;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// The page of the Relationship diagram tabs.
pub const DIAGRAM_PAGE: &str = "diagram";

/// The references kept, one entry per connection and database, and the reads under way.
#[derive(Default)]
pub struct Relations {
    kept: Mutex<KeptReferences>,
    /// The reads under way for the tabs, by connection and database: a tab that asks meanwhile waits for the same one.
    reading: Mutex<HashSet<(ConnectionId, String)>>,
    /// The sample of each diagram tab under way: its number, and what stops it.
    sampling: Mutex<HashMap<TabId, (u64, CancellationToken)>>,
    /// The number of the next sample of a diagram.
    next_sample: AtomicU64,
}

/// The references as the app's state keeps them: without the sampled values of the fields.
#[must_use]
pub fn stripped_graph(graph: &ReferenceGraph) -> ReferenceGraph {
    let mut stripped = graph.clone();
    for collection in &mut stripped.collections {
        for field in &mut collection.fields {
            field.values.clear();
        }
    }
    stripped
}

/// Changes what is kept, and mirrors it in the app's state when it changed.
pub fn change(services: &Services, event: &KeptEvent) {
    let shown = {
        let mut kept = lock(&services.relations.kept);
        let after = kept_after(&kept, event);
        if after == *kept {
            return;
        }
        *kept = after;
        kept.iter()
            .map(|entry| {
                let mut shown = entry.clone();
                shown.graph = entry.graph.as_ref().map(stripped_graph);
                to_json(&shown)
            })
            .collect()
    };
    services.state.dispatch(AppEvent::Relation(RelationStateEvent::Kept { kept: shown }));
}

/// The Relationship diagram tab of a database, when one is open.
fn diagram_tab_of(services: &Services, connection: &ConnectionId, database: &str) -> Option<TabId> {
    let state = services.state.get();
    state
        .tabs
        .tabs
        .iter()
        .find(|tab| {
            matches!(&tab.shows, TabShows::Page { page, connection: shown, database: Some(shown_database), .. }
                if page == DIAGRAM_PAGE && shown == connection && shown_database == database)
        })
        .map(|tab| tab.id.clone())
}

/// `relation.select-box` `{ connection, database, collection }`: the box selected and brought into view.
///
/// # Errors
/// Arguments that name no collection.
pub fn select_box(services: &Services, args: &Json) -> Result<Json, Thrown> {
    let connection = ConnectionId::from(needed_text(args, "connection")?);
    let database = needed_text(args, "database")?;
    if let Some(tab) = diagram_tab_of(services, &connection, database) {
        let collection = needed_text(args, "collection")?.to_owned();
        services.state.dispatch(AppEvent::Relation(RelationStateEvent::Select { tab, collection }));
    }
    Ok(Json::Null)
}

/// What `relation.detect` gives the MCP tool `describe_relations`: the collections and the relations of a graph.
#[must_use]
pub fn detect_reply(graph: &ReferenceGraph) -> Json {
    let collections: Vec<&str> = graph.collections.iter().map(|collection| collection.name.as_str()).collect();
    let relations: Vec<Json> = graph
        .relations
        .iter()
        .map(|relation| {
            let mut reply = JsonObject::new();
            reply.insert("kind".to_owned(), to_json(&relation.kind));
            reply.insert("from".to_owned(), json!(relation.from));
            reply.insert("to".to_owned(), json!(relation.to));
            if relation.kind != RelationKind::View {
                reply.insert("field".to_owned(), json!(relation.field));
                reply.insert("toField".to_owned(), json!(relation.to_field));
                reply.insert("many".to_owned(), json!(relation.several));
                reply.insert("matched".to_owned(), json!(relation.found));
                reply.insert("tested".to_owned(), json!(relation.looked_up));
            }
            Json::Object(reply)
        })
        .collect();
    json!({ "collections": collections, "relations": relations })
}

/// The sample of a database, followed on the status line as `relation.read`, its progress told to `progress` too.
async fn sampled(
    services: &Arc<Services>,
    asked: &ReferencesAsked,
    progress: TellProgress,
    stop: Option<CancellationToken>,
) -> Result<ReferenceGraph, Thrown> {
    let Some(runner) = services.runner() else { return Err(Thrown::message("Datardo is not ready yet.")) };
    let mut start = WorkStart::new("relation.read".into(), follow_text::finding(&asked.database));
    start.connection = Some(asked.connection.clone());
    start.cancel = stop;
    let work = runner.work().begin(start);
    let sending = Arc::downgrade(services);
    let telling = Arc::clone(&work);
    let ports = ReferencesPorts {
        send: Arc::new(move |request, cancel| {
            let services = sending.upgrade();
            Box::pin(async move {
                let Some(services) = services else { return Err(Thrown::cancelled()) };
                send(&services, &request, &cancel).await
            })
        }),
        progress: Arc::new(move |shown: String| {
            telling.change(WorkChange { title: Some(shown.clone()), ..WorkChange::default() });
            progress(shown);
        }),
    };
    let read = read_references(&ports, asked, work.token()).await;
    work.end(None);
    read
}

/// Finds the references of a database for its tabs, when they are found by themselves and none are kept or new.
pub fn ensure_references(services: &Arc<Services>, connection: &ConnectionId, database: &str) {
    let detect =
        matches!(setting(&services.state.get().settings, "datardo.relation.detect"), Ok(SettingValue::Boolean(true)));
    let key = (connection.clone(), database.to_owned());
    let place = KeptPlace { connection: connection.clone(), database: database.to_owned() };
    let needed = needs_reading(&lock(&services.relations.kept), &place, detect);
    if !needed || !lock(&services.relations.reading).insert(key.clone()) {
        return;
    }
    change(services, &KeptEvent::Reading { connection: place.connection.clone(), database: place.database.clone() });
    let asked = ReferencesAsked { connection: place.connection, database: place.database, size: BACKGROUND_SAMPLE };
    let reading = Arc::clone(services);
    spawn(async move {
        match sampled(&reading, &asked, Arc::new(|_| {}), None).await {
            Ok(graph) => change(&reading, &KeptEvent::Found { graph, connection: asked.connection.clone() }),
            Err(error) => {
                // A read that fails keeps nothing, and the old references stay as old: the next tab tries again.
                let failed =
                    KeptEvent::Failed { connection: asked.connection.clone(), database: asked.database.clone() };
                change(&reading, &failed);
                reading.log("relation.read", LogKind::Error, message_of(&error));
            }
        }
        lock(&reading.relations.reading).remove(&key);
    });
}

/// Tells the diagram tab how its sample goes, while that sample is the tab's latest.
fn tell_diagram(services: &Services, tab: &TabId, number: u64, progress: Option<String>, error: Option<String>) {
    let latest = lock(&services.relations.sampling).get(tab).is_some_and(|(latest, _)| *latest == number);
    if latest {
        let read = RelationStateEvent::DiagramRead { tab: tab.clone(), progress, error };
        services.state.dispatch(AppEvent::Relation(read));
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn size_of(value: Option<&Json>) -> u64 {
    value.and_then(Json::as_f64).filter(|size| *size >= 0.0).map_or(BACKGROUND_SAMPLE, |size| size as u64)
}

/// `relation.sample` `{ tab, connection, database, size }`: the sample of a Relationship diagram, which replaces the
/// references kept for the database once it ends; its progress, and the server's message when it fails, go to the tab.
///
/// # Errors
/// Arguments that name no tab or no database.
pub fn sample(services: &Arc<Services>, args: &Json) -> Result<Json, Thrown> {
    let tab = TabId::from(needed_text(args, "tab")?);
    let connection = ConnectionId::from(needed_text(args, "connection")?);
    let database = needed_text(args, "database")?.to_owned();
    let size = size_of(crate::actions::fields(args).get("size"));
    let stop = CancellationToken::new();
    let number = services.relations.next_sample.fetch_add(1, Ordering::SeqCst) + 1;
    if let Some((_, before)) = lock(&services.relations.sampling).insert(tab.clone(), (number, stop.clone())) {
        before.cancel();
    }
    tell_diagram(services, &tab, number, Some(diagram_text::LOADING.to_owned()), None);
    let sampling = Arc::clone(services);
    spawn(async move {
        let weak = Arc::downgrade(&sampling);
        let told = tab.clone();
        let progress: TellProgress = Arc::new(move |shown: String| {
            if let Some(services) = weak.upgrade() {
                tell_diagram(&services, &told, number, Some(shown), None);
            }
        });
        let asked = ReferencesAsked { connection: connection.clone(), database, size };
        match sampled(&sampling, &asked, progress, Some(stop.clone())).await {
            Ok(graph) => {
                change(&sampling, &KeptEvent::Found { graph, connection });
                tell_diagram(&sampling, &tab, number, None, None);
            }
            Err(error) => {
                let error = (!stop.is_cancelled()).then(|| message_of(&error));
                tell_diagram(&sampling, &tab, number, None, error);
            }
        }
        let mut samples = lock(&sampling.relations.sampling);
        if samples.get(&tab).is_some_and(|(latest, _)| *latest == number) {
            samples.remove(&tab);
        }
    });
    Ok(Json::Null)
}

/// `relation.detect` `{ connection, database, sample }`: the references of a database sampled again, kept, and given
/// to the MCP tool `describe_relations` as its collections and its relations.
///
/// # Errors
/// Arguments that name no database, the listing's error, or a cancel.
pub async fn detect(services: Arc<Services>, args: Json) -> Result<Json, Thrown> {
    let connection = ConnectionId::from(needed_text(&args, "connection")?);
    let database = needed_text(&args, "database")?.to_owned();
    let size = size_of(crate::actions::fields(&args).get("sample"));
    let asked = ReferencesAsked { connection: connection.clone(), database, size };
    let graph = sampled(&services, &asked, Arc::new(|_| {}), None).await?;
    let reply = detect_reply(&graph);
    change(&services, &KeptEvent::Found { graph, connection });
    Ok(reply)
}

/// Stops the sample of a diagram tab that closes.
fn stop_sample(services: &Services, tab: &TabId) {
    if let Some((_, stop)) = lock(&services.relations.sampling).get(tab) {
        stop.cancel();
    }
}

/// What follows an event of the app's state: the references of a connection that is disconnected or removed are
/// forgotten, and a diagram tab that closes forgets its diagram.
pub fn follow_event(services: &Services, event: &AppEvent) {
    match event {
        AppEvent::Connections(ConnectionsEvent::Removed { connection })
        | AppEvent::Connections(ConnectionsEvent::State {
            connection,
            state: ConnectionStateName::NotConnected | ConnectionStateName::Failed,
            ..
        }) => change(services, &KeptEvent::Forgotten { connection: connection.clone() }),
        AppEvent::Tabs(TabsEvent::Closed { tab, .. })
            if services.state.get().relation.diagrams.get(tab.as_str()).is_some() =>
        {
            stop_sample(services, tab);
            services.state.dispatch(AppEvent::Relation(RelationStateEvent::DiagramClosed { tab: tab.clone() }));
        }
        _ => {}
    }
}

/// The database of a feature's target or arguments.
fn database_of(intent: &Intent) -> Option<(ConnectionId, String)> {
    match &intent.target {
        Target::Collection { connection, database, .. } | Target::Database { connection, database } => {
            Some((connection.clone(), database.clone()))
        }
        _ => match (argument(intent, "connection"), argument(intent, "database")) {
            (Some(Json::String(connection)), Some(Json::String(database))) => {
                Some((ConnectionId::from(connection.as_str()), database.clone()))
            }
            _ => None,
        },
    }
}

/// The features after which the references of their database are forgotten (the cards of the manage area).
const FORGETTING: [&str; 3] = ["manage.rename-collection", "manage.drop-collection", "manage.drop-database"];

/// What the window started that changes the references kept: the documents of a collection tab shown (`query.run`)
/// find them, **Refresh** of the tree island makes them old, and renaming or dropping forgets them.
pub fn follow_intent(services: &Arc<Services>, intent: &Intent, result: &IntentResult) {
    let place = database_of(intent);
    let feature = intent.feature.as_str();
    if feature == "query.run" && matches!(result, IntentResult::Read { .. }) && place.is_some() {
        let state = services.state.get();
        let named = argument(intent, "tab").and_then(Json::as_str);
        let tab = state.tabs.tabs.iter().find(|each| Some(each.id.as_str()) == named);
        if let Some(TabShows::Collection { connection, database, .. }) = tab.map(|tab| &tab.shows) {
            ensure_references(services, connection, database);
        }
        return;
    }
    if feature == "tree.refresh" {
        let named = match argument(intent, "connection") {
            Some(Json::String(connection)) => Some(ConnectionId::from(connection.as_str())),
            _ => services.state.get().nav.current.clone(),
        };
        let database = match argument(intent, "database") {
            Some(Json::String(database)) => Some(database.clone()),
            _ => None,
        };
        if let Some(connection) = named {
            change(services, &KeptEvent::Refreshed { connection, database });
        }
        return;
    }
    if let (true, IntentResult::Done, Some((connection, database))) = (FORGETTING.contains(&feature), result, place) {
        change(services, &KeptEvent::DatabaseForgotten { connection, database });
    }
}

/// Forgets the references of a connection that is disconnected or removed, and the diagram of a tab that closes.
pub fn start(services: &Arc<Services>) {
    let weak = Arc::downgrade(services);
    services.state.listen(Arc::new(move |event, _| {
        if let Some(services) = weak.upgrade() {
            follow_event(&services, event);
        }
    }));
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use datardo_features::relation::types::{Relation, SampledCollection};

    fn relation(kind: RelationKind) -> Relation {
        Relation {
            from: "orders".to_owned(),
            field: if kind == RelationKind::View { String::new() } else { "customerId".to_owned() },
            field_label: "customerId".to_owned(),
            to: "customers".to_owned(),
            to_field: if kind == RelationKind::View { String::new() } else { "_id".to_owned() },
            several: false,
            kind,
            found: 18,
            looked_up: 20,
        }
    }

    mod relation_read {
        use super::*;

        #[test]
        fn gives_describe_relations_the_collections_and_the_relations() {
            let graph = ReferenceGraph {
                database: "shop".to_owned(),
                sample: 100,
                collections: vec![SampledCollection {
                    name: "orders".to_owned(),
                    view_on: None,
                    view: false,
                    documents: Some(3),
                    sampled: 3,
                    fields: Vec::new(),
                    unique: Vec::new(),
                    unreadable: None,
                }],
                relations: vec![relation(RelationKind::Reference), relation(RelationKind::View)],
            };
            assert_eq!(
                detect_reply(&graph),
                json!({
                    "collections": ["orders"],
                    "relations": [
                        { "kind": "reference", "from": "orders", "to": "customers", "field": "customerId",
                          "toField": "_id", "many": false, "matched": 18, "tested": 20 },
                        { "kind": "view", "from": "orders", "to": "customers" }
                    ]
                })
            );
        }
    }
}
