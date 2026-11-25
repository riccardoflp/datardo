//! Ported from `src/features/watch/visible-events.ts`
//! Feature: watch.visible-events. Keeps the newest 1,000 change events and counts those dropped ([`keep_newest`]), and
//! says which of them the list shows, newest first, after the type toggles and the search ([`visible_events`]).
//! Nothing is asked of the server: what it sends is narrowed by **Filter** (`watch.pipeline`).

use super::text::show_text;
use super::types::{EventCategory, WatchEvent, category_of};
use crate::js_like::json_text;
use datardo_shared::json::Json;
use datardo_shared::state::watch::newest_kept;
use datardo_shared::text_units::js_trim;
use serde::{Deserialize, Serialize};

pub use datardo_shared::state::watch::{KeptEvents, MOST_EVENTS};

/// Feature: watch.visible-events — the change events with those added, the newest 1,000, in order of arrival. The
/// pages of the app's state keep their lists with the same rule.
#[must_use]
pub fn keep_newest(events: &[WatchEvent], added: &[WatchEvent]) -> KeptEvents {
    newest_kept(events.to_vec(), added)
}

/// The number of kept change events of each type, hidden or not.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct EventCounts {
    /// **insert**.
    pub insert: u64,
    /// **update**.
    pub update: u64,
    /// **replace**.
    pub replace: u64,
    /// **delete**.
    pub delete: u64,
    /// **other**.
    pub other: u64,
}

impl EventCounts {
    /// The count of a type.
    #[must_use]
    pub fn get(&self, category: EventCategory) -> u64 {
        match category {
            EventCategory::Insert => self.insert,
            EventCategory::Update => self.update,
            EventCategory::Replace => self.replace,
            EventCategory::Delete => self.delete,
            EventCategory::Other => self.other,
        }
    }

    fn add(&mut self, category: EventCategory) {
        let count = match category {
            EventCategory::Insert => &mut self.insert,
            EventCategory::Update => &mut self.update,
            EventCategory::Replace => &mut self.replace,
            EventCategory::Delete => &mut self.delete,
            EventCategory::Other => &mut self.other,
        };
        *count += 1;
    }
}

/// What the list shows.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct VisibleEvents {
    /// Those that pass the toggles and the search, newest first.
    pub shown: Vec<WatchEvent>,
    /// The number of kept change events of each type, hidden or not.
    pub counts: EventCounts,
    /// *6 change events*, or *4 of 6 change events*.
    pub count: String,
}

/// Whether the text is, without regard to case, in what the search looks at of a change event.
#[must_use]
pub fn matches_search(event: &WatchEvent, search: &str) -> bool {
    let text = js_trim(search).to_lowercase();
    if text.is_empty() {
        return true;
    }
    let fields_text = |fields: Option<&datardo_shared::json::JsonObject>| {
        fields.map_or_else(String::new, |fields| json_text(&Json::Object(fields.clone())))
    };
    let places = [
        event.r#type.clone(),
        event.namespace.clone(),
        event.id.clone(),
        event.changes.clone(),
        fields_text(event.after.as_ref()),
        fields_text(event.updated.as_ref()),
    ];
    places.iter().any(|place| place.to_lowercase().contains(&text))
}

/// Feature: watch.visible-events — the change events shown, the counts of the toggles, and the count.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn visible_events(events: &[WatchEvent], hidden_types: &[EventCategory], search: &str) -> VisibleEvents {
    let mut counts = EventCounts::default();
    let mut shown: Vec<WatchEvent> = Vec::new();
    for event in events {
        let category = category_of(&event.r#type);
        counts.add(category);
        if !hidden_types.contains(&category) && matches_search(event, search) {
            shown.push(event.clone());
        }
    }
    shown.reverse();
    let count = show_text::count(shown.len() as f64, events.len() as f64);
    VisibleEvents { shown, counts, count }
}

#[cfg(test)]
mod tests {
    use super::super::types::EVENT_CATEGORIES;
    use super::*;
    use datardo_shared::json::JsonObject;
    use serde_json::json;

    fn fields(value: Json) -> Option<JsonObject> {
        value.as_object().cloned()
    }

    /// A change event as `watch.event-summary` writes it, with the fields the search reads.
    fn event(number: u64, r#type: &str, id: &str, after: Option<Json>, updated: Option<Json>) -> WatchEvent {
        WatchEvent {
            number,
            time: 5000.0,
            r#type: r#type.to_owned(),
            namespace: "shop.orders".to_owned(),
            id: id.to_owned(),
            changes: String::new(),
            updated: updated.and_then(fields),
            removed: None,
            truncated: None,
            after: after.and_then(fields),
            before: None,
            token: None,
            event: JsonObject::new(),
        }
    }

    fn events() -> Vec<WatchEvent> {
        vec![
            event(1, "insert", "1", Some(json!({ "_id": 1, "status": "new" })), None),
            event(2, "insert", "2", Some(json!({ "_id": 2, "status": "new" })), None),
            event(3, "insert", "3", Some(json!({ "_id": 3, "status": "new" })), None),
            event(4, "update", "1", None, Some(json!({ "status": "paid" }))),
            event(5, "update", "2", None, Some(json!({ "qty": 2 }))),
            event(6, "drop", "", None, None),
        ]
    }

    fn numbers(visible: &VisibleEvents) -> Vec<u64> {
        visible.shown.iter().map(|event| event.number).collect()
    }

    mod watch_visible_events {
        use super::*;

        #[test]
        fn gives_the_lines_and_the_count_of_each_row_of_the_card() {
            let all = visible_events(&events(), &[], "");
            assert_eq!(numbers(&all), [6, 5, 4, 3, 2, 1]);
            assert_eq!(all.count, "6 change events");
            assert_eq!(all.counts, EventCounts { insert: 3, update: 2, replace: 0, delete: 0, other: 1 });
            let no_updates = visible_events(&events(), &[EventCategory::Update], "");
            assert_eq!((numbers(&no_updates), no_updates.count.as_str()), (vec![6, 3, 2, 1], "4 of 6 change events"));
            let only_other = visible_events(
                &events(),
                &[EventCategory::Insert, EventCategory::Update, EventCategory::Delete, EventCategory::Replace],
                "",
            );
            let types: Vec<&str> = only_other.shown.iter().map(|event| event.r#type.as_str()).collect();
            assert_eq!((types, only_other.count.as_str()), (vec!["drop"], "1 of 6 change events"));
            assert_eq!(numbers(&visible_events(&events(), &[], "PAID")), [4]);
            assert_eq!(visible_events(&events(), &[], "drop").count, "1 of 6 change events");
        }

        #[test]
        fn keeps_the_newest_1_000_and_counts_those_dropped() {
            let many: Vec<WatchEvent> = (1..=1000).map(|number| event(number, "drop", "", None, None)).collect();
            let added: Vec<WatchEvent> = (1001..=1005).map(|number| event(number, "drop", "", None, None)).collect();
            let kept = keep_newest(&many, &added);
            assert_eq!(kept.events.len(), 1000);
            assert_eq!(kept.events.first().map(|event| event.number), Some(6));
            assert_eq!(kept.dropped, 5);
        }

        #[test]
        fn finds_a_value_that_only_the_document_after_has_and_counts_hidden_types() {
            let update = event(7, "update", "1", Some(json!({ "city": "Rome" })), Some(json!({})));
            assert_eq!(visible_events(std::slice::from_ref(&update), &[], "rome").shown.len(), 1);
            let mut with_update = events();
            with_update.push(update);
            assert_eq!(visible_events(&with_update, &[EventCategory::Update], "").counts.update, 3);
            assert!(visible_events(&events(), &EVENT_CATEGORIES, "").shown.is_empty());
        }
    }
}
