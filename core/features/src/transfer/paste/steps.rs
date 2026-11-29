//! The steps of a paste, collection by collection (`transfer.paste`), which a move between connections takes too
//! (`transfer.move`): each collection is a group (D31), so that one that fails stops only itself and the ones after
//! it are pasted; the views come after the collections.

use super::reads::{BothListed, Details, Listed};
use super::text;
use crate::transfer::types::{
    Fed, FedMethod, Namespace, copied_options, create_collection_step, drop_step, fed_step, index_steps, view_options,
};
use crate::tree::paste_plan::{PasteAction, PasteItem};
use datardo_shared::feature::{Context, EngineStep, Step};
use datardo_shared::feed::{DocumentsFeed, FedWork};
use datardo_shared::ids::ConnectionId;
use serde_json::json;
use std::collections::BTreeMap;

/// A paste once everything is known: where from, where to, what each pasted name does.
pub struct Pasting<'a> {
    /// The copied database's connection.
    pub source: ConnectionId,
    /// The copied database.
    pub source_database: String,
    /// The destination's connection.
    pub destination: ConnectionId,
    /// The destination's name, for the texts.
    pub destination_name: String,
    /// The destination database.
    pub database: String,
    /// What both databases hold.
    pub listed: &'a BothListed,
    /// The indexes and count of each collection pasted.
    pub details: &'a BTreeMap<String, Details>,
    /// What each pasted name does.
    pub items: Vec<PasteItem>,
    /// Each fed step fails when a document is not written, so that the move's drop of the source runs only when
    /// every document was (`transfer.move`).
    pub whole: bool,
}

impl Pasting<'_> {
    /// The source of an item, as listed.
    #[must_use]
    pub fn listed_of(&self, item: &PasteItem) -> Option<&Listed> {
        self.listed.sources.iter().find(|each| each.name == item.source)
    }

    /// The documents of an item's source.
    #[must_use]
    pub fn count_of(&self, item: &PasteItem) -> f64 {
        self.details.get(&item.source).map_or(0.0, |details| details.count)
    }

    /// The destination of an item.
    #[must_use]
    pub fn to(&self, item: &PasteItem) -> Namespace {
        Namespace {
            connection: self.destination.clone(),
            database: self.database.clone(),
            collection: item.target.clone(),
        }
    }

    /// The source of an item.
    #[must_use]
    pub fn from(&self, item: &PasteItem) -> Namespace {
        Namespace {
            connection: self.source.clone(),
            database: self.source_database.clone(),
            collection: item.source.clone(),
        }
    }

    /// The items that write, collections first, then views.
    #[must_use]
    pub fn written(&self) -> Vec<&PasteItem> {
        let writes = |item: &&PasteItem| !matches!(item.action, PasteAction::Skip { .. });
        let collections = self.items.iter().filter(|item| !item.view).filter(writes);
        collections.chain(self.items.iter().filter(|item| item.view).filter(writes)).collect()
    }
}

fn grouped(mut step: EngineStep, group: &str) -> Step {
    step.group = Some(group.to_owned());
    Step::Engine(step)
}

/// The fed step of a collection: its documents read with no filter, inserted batch by batch, or replaced by `_id`
/// with **Replace matching**.
fn documents_step(context: &Context, pasting: &Pasting<'_>, item: &PasteItem) -> EngineStep {
    let (from, to) = (pasting.from(item), pasting.to(item));
    let feed = DocumentsFeed::Query {
        connection: from.connection.clone(),
        database: from.database.clone(),
        collection: from.collection.clone(),
        filter: json!({}),
    };
    let fed = Fed {
        method: if item.action == PasteAction::Replace { FedMethod::BulkWrite } else { FedMethod::InsertMany },
        options: json!({ "ordered": false }).as_object().cloned().unwrap_or_default(),
        from: format!("documents of {}", from.collection),
        feed,
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let work = FedWork {
        title: text::progress_title(
            &format!("{}.{}", from.database, from.collection),
            &format!("{} › {}.{}", pasting.destination_name, to.database, to.collection),
        ),
        total: Some(pasting.count_of(item) as u64),
        unit: Some("documents".to_owned()),
        before: None,
    };
    let mut step = fed_step(&to, fed, &context.target, Some(work));
    if let Some(fed) = step.fed.as_mut() {
        fed.whole = pasting.whole;
    }
    step
}

/// The steps of one item, in its group: the drop of **Drop and recreate**, the creation, the documents and the indexes
/// of a collection; the creation of a view with its definition.
#[must_use]
pub fn item_steps(context: &Context, pasting: &Pasting<'_>, item: &PasteItem) -> Vec<Step> {
    let to = pasting.to(item);
    let target = &context.target;
    let group = item.target.as_str();
    let mut steps = Vec::new();
    if item.action == PasteAction::Drop {
        steps.push(grouped(drop_step(&to, target), group));
    }
    let options = pasting.listed_of(item).map(|listed| listed.options.clone());
    if item.view {
        steps.push(grouped(create_collection_step(&to, view_options(options.as_ref()), target), group));
        return steps;
    }
    if matches!(item.action, PasteAction::Create | PasteAction::Drop) {
        steps.push(grouped(create_collection_step(&to, copied_options(options.as_ref()), target), group));
    }
    steps.push(grouped(documents_step(context, pasting, item), group));
    let indexes = pasting.details.get(&item.source).map(|details| details.indexes.clone()).unwrap_or_default();
    steps.extend(index_steps(&to, &indexes, target).into_iter().map(|step| grouped(step, group)));
    steps
}

/// The steps of every item that writes, collections first.
#[must_use]
pub fn paste_steps(context: &Context, pasting: &Pasting<'_>) -> Vec<Step> {
    pasting.written().into_iter().flat_map(|item| item_steps(context, pasting, item)).collect()
}
