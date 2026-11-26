//! Ported from `src/main/relations.ts`
//!
//! What the relation area does in the core (`relation.read`, "The references kept"): the references of each database,
//! kept until Datardo quits, mirrored in the app's state without the sampled values for the tabs, the inspector island
//! and the diagram, and what makes them old or forgets them (an event of the state, or a feature the window started:
//! [`follow_intent`]); the box of an open diagram selected; a diagram tab that closes forgotten.
//!
//! The reads themselves (the background sample of a database whose collection tab shows its documents, the sample of a
//! Relationship diagram, `relation.detect` for the MCP tool `describe_relations`) wait for `relation.read`
//! (`src/main/relation-read.ts` and `src/features/relation/read.ts`), which is not ported yet: until then nothing is
//! found, and what is kept stays empty.

use crate::app_reads::needed_text;
use crate::query::argument;
use crate::services::Services;
use crate::stores::lock;
use datardo_features::relation::kept::references::{KeptEvent, KeptReferences, kept_after};
use datardo_features::relation::types::{ReferenceGraph, RelationKind};
use datardo_runner::Thrown;
use datardo_runner::ports::StateHolder;
use datardo_shared::bridge::{Intent, IntentResult};
use datardo_shared::connection::ConnectionStateName;
use datardo_shared::ids::{ConnectionId, TabId};
use datardo_shared::json::{Json, JsonObject, to_json};
use datardo_shared::state::AppEvent;
use datardo_shared::state::connections::ConnectionsEvent;
use datardo_shared::state::relation::RelationStateEvent;
use datardo_shared::state::tabs::{TabShows, TabsEvent};
use datardo_shared::target::Target;
use serde_json::json;
use std::sync::{Arc, Mutex};

/// The page of the Relationship diagram tabs.
pub const DIAGRAM_PAGE: &str = "diagram";

/// The references kept, one entry per connection and database.
#[derive(Default)]
pub struct Relations {
    kept: Mutex<KeptReferences>,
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

/// What the window started that changes the references kept: **Refresh** of the tree island makes them old, and
/// renaming or dropping forgets them. The documents of a collection tab shown (`query.run`) would find them, which
/// waits for `relation.read`.
pub fn follow_intent(services: &Services, intent: &Intent, result: &IntentResult) {
    let place = database_of(intent);
    let feature = intent.feature.as_str();
    if feature == "query.run" && matches!(result, IntentResult::Read { .. }) && place.is_some() {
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
