//! Ported from `src/features/watch/types.ts`
//! The types of the Watch changes area: what is watched, a change event as the list holds it
//! (`watch.event-summary`), and the five types of the toggles (`watch.visible-events`). They are those of the part
//! `watch` of the app's state, where the pages are kept.

pub use datardo_shared::state::watch::{EventCategory, TruncatedArray, WatchEvent, Watched};

/// The types of the toggles, in the order of the page.
pub const EVENT_CATEGORIES: [EventCategory; 5] =
    [EventCategory::Insert, EventCategory::Update, EventCategory::Replace, EventCategory::Delete, EventCategory::Other];

/// The type of the toggles a change event is of: its own for the four writes, **other** for every other.
#[must_use]
pub fn category_of(r#type: &str) -> EventCategory {
    match r#type {
        "insert" => EventCategory::Insert,
        "update" => EventCategory::Update,
        "replace" => EventCategory::Replace,
        "delete" => EventCategory::Delete,
        _ => EventCategory::Other,
    }
}

/// What is watched as the toolbar writes it: `shop.orders`, `shop`, or `None` for all databases.
#[must_use]
pub fn watched_place(watched: &Watched) -> Option<String> {
    let database = watched.database.as_ref()?;
    Some(match &watched.collection {
        None => database.clone(),
        Some(collection) => format!("{database}.{collection}"),
    })
}
