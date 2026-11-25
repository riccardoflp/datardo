//! Ported from `src/features/tree/parts/exclusion-plan.ts`
//! What `tree.exclude-from-searches` is started on, as the menus of the tree and of a connection give it, and the plan
//! of its one app step, which writes the connection's entry of the saved connections (`tree.excluded`).

use crate::tree::excluded::{Exclusion, KeyedTarget, exclusion_key, exclusion_of};
use crate::tree::text;
use crate::tree::types::{CollectionKind, NodeRef, is_object};
use datardo_shared::connection::ConnectionView;
use datardo_shared::exclusion::True;
use datardo_shared::feature::{AppStep, NO_DANGER, Outcome, Plan, Step, Undo, run};
use datardo_shared::json::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// A database, a collection or a view, or a bucket, as the arguments of the feature name it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ExclusionNode {
    /// The database.
    pub database: String,
    /// The collection or the view.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection: Option<String>,
    /// A view, which the step names `the view`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<True>,
    /// The bucket.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bucket: Option<String>,
}

/// What the entry does: leave out of searches, or put back.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExclusionAction {
    /// Leave out of searches.
    Exclude,
    /// Put back.
    Include,
}

/// The node of the arguments of a node of the tree: a database, a collection, a view or a bucket; none otherwise.
#[must_use]
pub fn exclusion_node_of(node: &NodeRef) -> Option<ExclusionNode> {
    match node {
        NodeRef::Database { database } => {
            Some(ExclusionNode { database: database.clone(), collection: None, view: None, bucket: None })
        }
        NodeRef::Collection { database, name, collection_kind, .. } => Some(ExclusionNode {
            database: database.clone(),
            collection: Some(name.clone()),
            view: (*collection_kind == CollectionKind::View).then_some(True),
            bucket: None,
        }),
        NodeRef::Bucket { database, name } => {
            Some(ExclusionNode { database: database.clone(), collection: None, view: None, bucket: Some(name.clone()) })
        }
        NodeRef::RedisDatabase { .. }
        | NodeRef::Namespace { .. }
        | NodeRef::EmptyDatabases { .. }
        | NodeRef::Pin { .. }
        | NodeRef::Page { .. }
        | NodeRef::Heading { .. } => None,
    }
}

/// What an exclusion is looked up for, for a node.
#[must_use]
pub fn target_of_exclusion_node(node: &ExclusionNode) -> KeyedTarget {
    if let Some(bucket) = &node.bucket {
        return KeyedTarget::Bucket { database: node.database.clone(), bucket: bucket.clone() };
    }
    match &node.collection {
        None => KeyedTarget::Database { database: node.database.clone() },
        Some(collection) => KeyedTarget::Collection { database: node.database.clone(), collection: collection.clone() },
    }
}

/// A text field of a node of the arguments that is not empty.
fn named(each: &Json, name: &str) -> Option<String> {
    each.get(name).and_then(Json::as_str).filter(|text| !text.is_empty()).map(str::to_owned)
}

/// The nodes of the arguments, `nodes: [{ database, collection?, view?, bucket? }]`; those that are not, left out.
#[must_use]
pub fn exclusion_nodes_of(value: Option<&Json>) -> Vec<ExclusionNode> {
    let Some(items) = value.and_then(Json::as_array) else {
        return Vec::new();
    };
    items
        .iter()
        .filter(|each| is_object(each))
        .filter_map(|each| {
            Some(ExclusionNode {
                database: named(each, "database")?,
                collection: named(each, "collection"),
                view: (each.get("view") == Some(&Json::Bool(true))).then_some(True),
                bucket: named(each, "bucket"),
            })
        })
        .collect()
}

/// How the step names a node: `the database archive`, `the collection shop.logs`, `the GridFS bucket media.fs`.
fn words_of(node: &ExclusionNode) -> String {
    if let Some(bucket) = &node.bucket {
        return text::exclusions::bucket(&node.database, bucket);
    }
    let Some(collection) = &node.collection else {
        return text::exclusions::database(&node.database);
    };
    let namespace = format!("{}.{collection}", node.database);
    if node.view.is_some() { text::exclusions::view(&namespace) } else { text::exclusions::collection(&namespace) }
}

/// The order of the step: databases, then collections and views, then buckets, each by its key.
fn order_of(node: &ExclusionNode) -> u8 {
    if node.bucket.is_some() {
        2
    } else if node.collection.is_none() {
        0
    } else {
        1
    }
}

fn sorted(mut nodes: Vec<ExclusionNode>) -> Vec<ExclusionNode> {
    let key_of = |node: &ExclusionNode| exclusion_key(&target_of_exclusion_node(node));
    nodes.sort_by(|one, other| {
        order_of(one).cmp(&order_of(other)).then_with(|| key_of(one).encode_utf16().cmp(key_of(other).encode_utf16()))
    });
    nodes
}

/// Whether a node has an entry of its own.
#[must_use]
pub fn is_own_excluded(connection: &ConnectionView, node: &ExclusionNode) -> bool {
    exclusion_of(connection, &target_of_exclusion_node(node).into()) == Exclusion::Own
}

fn plan_of(action: ExclusionAction, steps: Vec<Step>) -> Outcome {
    let (title, cannot) = match action {
        ExclusionAction::Exclude => (text::menu::EXCLUDE_FROM_SEARCHES, text::exclusions::cannot_undo::EXCLUDE),
        ExclusionAction::Include => (text::menu::INCLUDE_IN_SEARCHES, text::exclusions::cannot_undo::INCLUDE),
    };
    run(Plan {
        title: title.to_owned(),
        steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: cannot.to_owned() },
        publishes: false,
        after: Vec::new(),
    })
}

/// The plan of one app step that adds the keys of the nodes to `exclusions`, or removes them: only the nodes it
/// changes are in the step, and with none there is nothing to do.
#[must_use]
pub fn nodes_plan(connection: &ConnectionView, nodes: &[ExclusionNode], action: ExclusionAction) -> Outcome {
    let changed = sorted(
        nodes
            .iter()
            .filter(|node| is_own_excluded(connection, node) == (action == ExclusionAction::Include))
            .cloned()
            .collect(),
    );
    let mut keys: Vec<String> = Vec::new();
    for key in changed.iter().map(|node| exclusion_key(&target_of_exclusion_node(node))) {
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    let words: Vec<String> = changed.iter().map(words_of).collect();
    let name = &connection.saved.name;
    let step = Step::App(AppStep {
        text: match action {
            ExclusionAction::Exclude => text::exclusions::exclude(name, &words),
            ExclusionAction::Include => text::exclusions::include(name, &words),
        },
        on_failure: None,
        group: None,
        action: "tree.exclude-from-searches".to_owned(),
        args: json!({
            "connection": connection.saved.id,
            "keys": keys,
            "excluded": action == ExclusionAction::Exclude,
        }),
    });
    plan_of(action, if changed.is_empty() { Vec::new() } else { vec![step] })
}

/// The plan of one app step that writes `excluded: true` on the connection, or removes it.
#[must_use]
pub fn connection_plan(connection: &ConnectionView, action: ExclusionAction) -> Outcome {
    let unchanged = connection.saved.excluded.is_some() == (action == ExclusionAction::Exclude);
    let name = &connection.saved.name;
    let step = Step::App(AppStep {
        text: match action {
            ExclusionAction::Exclude => text::exclusions::exclude_connection(name),
            ExclusionAction::Include => text::exclusions::include_connection(name),
        },
        on_failure: None,
        group: None,
        action: "tree.exclude-from-searches".to_owned(),
        args: json!({ "connection": connection.saved.id, "excluded": action == ExclusionAction::Exclude }),
    });
    plan_of(action, if unchanged { Vec::new() } else { vec![step] })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::testing::{mongo_connection, redis_connection};
    use datardo_shared::json::to_json;

    /// The plans TypeScript gives for the same nodes, written by `parts/exclusion-plan.ts`.
    const EXPECTED: &str = include_str!("../../../tests/fixtures/tree/exclusion-plans.json");

    fn expected(name: &str) -> Json {
        let all: Json = serde_json::from_str(EXPECTED).unwrap_or_default();
        all.get(name).cloned().unwrap_or_default()
    }

    fn local() -> ConnectionView {
        mongo_connection(json!({ "exclusions": ["archive", "shop.logs"] }))
    }

    fn nodes() -> Vec<ExclusionNode> {
        exclusion_nodes_of(Some(&json!([
            { "database": "media", "bucket": "fs" },
            { "database": "shop", "collection": "logs" },
            { "database": "shop", "collection": "active", "view": true },
            { "database": "archive" },
            { "database": "crm" },
            { "database": "shop", "collection": "orders" },
            { "database": "" },
            "shop",
            { "database": "crm", "collection": "", "bucket": "" },
        ])))
    }

    #[test]
    fn reads_the_nodes_of_the_arguments_and_leaves_out_those_that_are_not() {
        assert_eq!(to_json(&nodes()), expected("nodes"));
        assert!(exclusion_nodes_of(Some(&json!("archive"))).is_empty());
        assert!(exclusion_nodes_of(None).is_empty());
    }

    #[test]
    fn plans_one_step_with_the_nodes_it_changes_databases_first_then_collections_then_buckets() {
        assert_eq!(to_json(&nodes_plan(&local(), &nodes(), ExclusionAction::Exclude)), expected("exclude"));
        assert_eq!(to_json(&nodes_plan(&local(), &nodes(), ExclusionAction::Include)), expected("include"));
        assert_eq!(to_json(&nodes_plan(&local(), &[], ExclusionAction::Exclude)), expected("nothing"));
    }

    #[test]
    fn plans_the_step_of_the_whole_connection_only_when_it_changes() {
        let cache = redis_connection(json!({}));
        assert_eq!(to_json(&connection_plan(&cache, ExclusionAction::Exclude)), expected("connectionExclude"));
        assert_eq!(to_json(&connection_plan(&cache, ExclusionAction::Include)), expected("connectionInclude"));
    }

    #[test]
    fn gives_the_node_of_a_node_of_the_tree() {
        let view = NodeRef::Collection {
            database: "shop".into(),
            name: "active".into(),
            collection_kind: CollectionKind::View,
            system: false,
        };
        assert_eq!(
            to_json(&exclusion_node_of(&view)),
            json!({ "database": "shop", "collection": "active", "view": true })
        );
        let bucket = NodeRef::Bucket { database: "media".into(), name: "fs".into() };
        assert_eq!(to_json(&exclusion_node_of(&bucket)), json!({ "database": "media", "bucket": "fs" }));
        assert_eq!(exclusion_node_of(&NodeRef::RedisDatabase { database: 0 }), None);
    }
}
