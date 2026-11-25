//! The part of the app's state about the Watch changes pages (watch.md), one for each tab: what is watched, the
//! stream, the change events kept and held, the resume token, and what the tab remembers (the text of **Filter**,
//! **Current document on update**, the types hidden and the search). The main process changes it from the stream
//! (`watch.stream`) and from the app steps of `watch.pause`, `watch.stop`, `watch.clear` and `watch.visible-events`;
//! the window draws the pages from it. Nothing of it is saved but what the tab remembers, which the tab keeps.
//!
//! The list never grows without bound: a page keeps the newest 1,000 change events, and holds at most as many while
//! it is paused (`watch.visible-events`, `watch.pause`). Ported from `src/shared/state/watch.ts`.

use super::js::present_json;
use super::record::Record;
use crate::json::{Json, JsonObject, serialize_js_number};
use serde::{Deserialize, Serialize};

/// A document as canonical Extended JSON.
pub type JsonFields = JsonObject;

/// What a page watches: a collection, a database, or the whole deployment of a connection.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Watched {
    /// The connection.
    pub connection: String,
    /// The database, unless the whole deployment is watched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
    /// The collection, when one is watched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection: Option<String>,
}

/// A truncated array of an update: its field path and its new size.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct TruncatedArray {
    /// Its field path.
    pub field: String,
    /// Its new size.
    pub size: u64,
}

/// A change event as the list holds it: what its line shows and what the inspector reads (`watch.event-summary`).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct WatchEvent {
    /// Its number in the page, from 1.
    pub number: u64,
    /// In milliseconds since 1970.
    #[serde(serialize_with = "serialize_js_number")]
    pub time: f64,
    /// Its `operationType`.
    pub r#type: String,
    /// `<database>.<collection>`, or only the database.
    pub namespace: String,
    /// The `_id` of the document in mongosh syntax; empty when the change event is not about a document.
    pub id: String,
    /// The text of **changes**.
    pub changes: String,
    /// For an update: the fields it set with their values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated: Option<JsonFields>,
    /// For an update: the fields it removed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed: Option<Vec<String>>,
    /// For an update: the arrays it truncated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<Vec<TruncatedArray>>,
    /// The document after (`fullDocument`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<JsonFields>,
    /// The document before (`fullDocumentBeforeChange`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<JsonFields>,
    /// The resume token: the `_id` of the change event.
    #[serde(default, deserialize_with = "present_json", skip_serializing_if = "Option::is_none")]
    pub token: Option<Json>,
    /// The change event as the server sent it, as canonical Extended JSON.
    pub event: JsonFields,
}

/// The five types of the toggles.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum EventCategory {
    Insert,
    Update,
    Replace,
    Delete,
    Other,
}

/// The change events a page keeps, and holds while paused.
pub const MOST_EVENTS: usize = 1000;

/// The change events kept, in order of arrival, and how many of the oldest were dropped.
#[derive(Clone, PartialEq, Debug)]
pub struct KeptEvents {
    /// The change events kept.
    pub events: Vec<WatchEvent>,
    /// How many were dropped.
    pub dropped: u64,
}

/// The change events with those added: the newest [`MOST_EVENTS`], in order of arrival.
#[must_use]
pub fn newest_kept(events: Vec<WatchEvent>, added: &[WatchEvent]) -> KeptEvents {
    let mut all = events;
    all.extend_from_slice(added);
    let dropped = all.len().saturating_sub(MOST_EVENTS);
    all.drain(..dropped);
    KeptEvents { events: all, dropped: dropped as u64 }
}

/// Where the stream of a page is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum StreamStatus {
    Starting,
    Watching,
    Stopped,
    Error,
}

/// What the page says above the list.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum PageMessage {
    /// The server is a standalone: it has no change streams.
    Standalone {
        /// The text.
        text: String,
    },
    /// The stream failed.
    Error {
        /// The text.
        text: String,
    },
    /// The stream was invalidated.
    Invalidated,
}

/// What a tab remembers of its page, also across a restart (`tab.restore`).
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchMemory {
    /// The text of **Filter**.
    pub filter: String,
    /// **Current document on update**.
    pub full_document: bool,
    /// The types hidden.
    pub hidden_types: Vec<EventCategory>,
    /// The search.
    pub search: String,
}

/// What a `remembered` event sets (`Partial<WatchMemory>`).
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(missing_docs)]
pub struct WatchMemoryChange {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub full_document: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden_types: Option<Vec<EventCategory>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search: Option<String>,
}

/// The page of one tab: what its tab remembers ([`WatchMemory`]'s fields), and the stream and its list.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchPage {
    /// The text of **Filter**.
    pub filter: String,
    /// **Current document on update**.
    pub full_document: bool,
    /// The types hidden.
    pub hidden_types: Vec<EventCategory>,
    /// The search.
    pub search: String,
    /// What is watched.
    pub watched: Watched,
    /// Where the stream is.
    pub status: StreamStatus,
    /// What the page says above the list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<PageMessage>,
    /// The change events of the list, in order of arrival.
    pub events: Vec<WatchEvent>,
    /// Whether the list is paused.
    pub paused: bool,
    /// The change events it holds while paused.
    pub held: Vec<WatchEvent>,
    /// The oldest change events dropped by the cap, while kept or held.
    pub dropped: u64,
    /// The number of the next change event.
    pub next_number: u64,
    /// The last resume token the stream gave.
    #[serde(default, deserialize_with = "present_json", skip_serializing_if = "Option::is_none")]
    pub resume_token: Option<Json>,
    /// Whether the last resume token is that of an `invalidate` (`startAfter`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_invalidate: Option<bool>,
    /// Whether the watched collection records pre-images; unknown until read, and for a database or the deployment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pre_images: Option<bool>,
    /// The version of the server, once the stream asked it (pre-images exist from MongoDB 6.0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_version: Option<String>,
    /// The number of the change event the inspector shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<u64>,
}

impl WatchPage {
    /// What its tab remembers.
    #[must_use]
    pub fn memory(&self) -> WatchMemory {
        WatchMemory {
            filter: self.filter.clone(),
            full_document: self.full_document,
            hidden_types: self.hidden_types.clone(),
            search: self.search.clone(),
        }
    }
}

/// The pages, by the identifier of their tab.
pub type WatchPages = Record<WatchPage>;

/// What a tab remembers when nothing was changed: **Current document on update** on, nothing hidden.
#[must_use]
pub fn default_memory() -> WatchMemory {
    WatchMemory { filter: String::new(), full_document: true, hidden_types: Vec::new(), search: String::new() }
}

/// What changes a page; in the app's events, tagged with `slice: 'watch'` too.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum WatchPageEvent {
    /// A page opened, or was restored.
    Opened {
        /// Its tab.
        tab: String,
        /// What it watches.
        watched: Watched,
        /// What its tab remembers.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        memory: Option<WatchMemory>,
    },
    /// The stream is starting.
    Starting {
        /// The tab.
        tab: String,
    },
    /// The stream gave change events.
    Received {
        /// The tab.
        tab: String,
        /// The change events.
        events: Vec<WatchEvent>,
        /// The resume token of the batch.
        #[serde(default, deserialize_with = "present_json", skip_serializing_if = "Option::is_none")]
        resume_token: Option<Json>,
        /// Whether the stream was invalidated.
        invalidated: bool,
    },
    /// The stream failed.
    Failed {
        /// The tab.
        tab: String,
        /// What the page says.
        message: PageMessage,
    },
    /// The stream stopped.
    Stopped {
        /// The tab.
        tab: String,
    },
    /// The list was paused or resumed.
    Paused {
        /// The tab.
        tab: String,
        /// Whether it is paused.
        paused: bool,
    },
    /// The list was cleared.
    Cleared {
        /// The tab.
        tab: String,
    },
    /// What the tab remembers changed.
    Remembered {
        /// The tab.
        tab: String,
        /// What changed.
        memory: WatchMemoryChange,
    },
    /// Whether the collection records pre-images was read.
    PreImages {
        /// The tab.
        tab: String,
        /// Whether it does.
        recorded: bool,
    },
    /// The version of the server was read.
    ServerVersion {
        /// The tab.
        tab: String,
        /// The version.
        version: String,
    },
    /// A change event was selected, or none.
    Selected {
        /// The tab.
        tab: String,
        /// Its number.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        number: Option<u64>,
    },
    /// The tab closed.
    Closed {
        /// The tab.
        tab: String,
    },
}

impl WatchPageEvent {
    /// The tab the event is about.
    #[must_use]
    pub fn tab(&self) -> &str {
        match self {
            Self::Opened { tab, .. }
            | Self::Starting { tab }
            | Self::Received { tab, .. }
            | Self::Failed { tab, .. }
            | Self::Stopped { tab }
            | Self::Paused { tab, .. }
            | Self::Cleared { tab }
            | Self::Remembered { tab, .. }
            | Self::PreImages { tab, .. }
            | Self::ServerVersion { tab, .. }
            | Self::Selected { tab, .. }
            | Self::Closed { tab } => tab,
        }
    }
}

/// The events of this part of the state: a [`WatchPageEvent`], tagged with `slice: 'watch'` in [`super::AppEvent`].
pub type WatchStateEvent = WatchPageEvent;

/// No page open.
#[must_use]
pub fn initial_watch_state() -> WatchPages {
    Record::new()
}

/// A page just opened, or restored: stopped, with an empty list, and with what its tab remembers.
#[must_use]
pub fn new_page(watched: Watched, memory: WatchMemory) -> WatchPage {
    WatchPage {
        filter: memory.filter,
        full_document: memory.full_document,
        hidden_types: memory.hidden_types,
        search: memory.search,
        watched,
        status: StreamStatus::Stopped,
        message: None,
        events: Vec::new(),
        paused: false,
        held: Vec::new(),
        dropped: 0,
        next_number: 1,
        resume_token: None,
        after_invalidate: None,
        pre_images: None,
        server_version: None,
        selected: None,
    }
}

/// The page with what it held added to the list, under the cap, and its pause ended.
#[must_use]
pub fn end_pause(page: WatchPage) -> WatchPage {
    if !page.paused && page.held.is_empty() {
        return page;
    }
    let kept = newest_kept(page.events, &page.held);
    WatchPage { paused: false, held: Vec::new(), events: kept.events, dropped: page.dropped + kept.dropped, ..page }
}

/// The page once the selected change event is gone from the list: nothing selected.
fn kept_selection(page: WatchPage) -> WatchPage {
    match page.selected {
        Some(selected) if !page.events.iter().any(|event| event.number == selected) => {
            WatchPage { selected: None, ..page }
        }
        _ => page,
    }
}

fn received(page: WatchPage, events: &[WatchEvent], resume_token: Option<&Json>, invalidated: bool) -> WatchPage {
    let last = events.last();
    // `event.resumeToken ?? last?.token`: a token of `null` counts as none.
    let token = match resume_token {
        Some(token) if !token.is_null() => Some(token.clone()),
        _ => last.and_then(|last| last.token.clone()),
    };
    let mut listed = page;
    if let Some(last) = last {
        listed.next_number = listed.next_number.max(last.number + 1);
    }
    if let Some(token) = token {
        listed.resume_token = Some(token);
        listed.after_invalidate = Some(invalidated);
    }
    if listed.status == StreamStatus::Starting {
        listed.status = StreamStatus::Watching;
    }
    if listed.paused {
        let added = newest_kept(std::mem::take(&mut listed.held), events);
        listed.held = added.events;
        listed.dropped += added.dropped;
    } else {
        let added = newest_kept(std::mem::take(&mut listed.events), events);
        listed.events = added.events;
        listed.dropped += added.dropped;
    }
    if !invalidated {
        return kept_selection(listed);
    }
    kept_selection(WatchPage {
        status: StreamStatus::Stopped,
        message: Some(PageMessage::Invalidated),
        ..end_pause(listed)
    })
}

/// The page after an event; none once its tab is closed.
#[must_use]
pub fn reduce_page(page: WatchPage, event: &WatchPageEvent) -> Option<WatchPage> {
    Some(match event {
        WatchPageEvent::Opened { .. } => page,
        WatchPageEvent::Starting { .. } => {
            WatchPage { message: None, status: StreamStatus::Starting, ..end_pause(page) }
        }
        WatchPageEvent::Received { events, resume_token, invalidated, .. } => {
            received(page, events, resume_token.as_ref(), *invalidated)
        }
        WatchPageEvent::Failed { message, .. } => {
            kept_selection(WatchPage { status: StreamStatus::Error, message: Some(message.clone()), ..end_pause(page) })
        }
        WatchPageEvent::Stopped { .. } => {
            kept_selection(WatchPage { status: StreamStatus::Stopped, ..end_pause(page) })
        }
        WatchPageEvent::Paused { paused, .. } => {
            if *paused {
                WatchPage { paused: true, ..page }
            } else {
                kept_selection(end_pause(page))
            }
        }
        WatchPageEvent::Cleared { .. } => {
            WatchPage { selected: None, events: Vec::new(), held: Vec::new(), dropped: 0, ..page }
        }
        WatchPageEvent::Remembered { memory, .. } => {
            let memory = memory.clone();
            WatchPage {
                filter: memory.filter.unwrap_or(page.filter),
                full_document: memory.full_document.unwrap_or(page.full_document),
                hidden_types: memory.hidden_types.unwrap_or(page.hidden_types),
                search: memory.search.unwrap_or(page.search),
                ..page
            }
        }
        WatchPageEvent::PreImages { recorded, .. } => WatchPage { pre_images: Some(*recorded), ..page },
        WatchPageEvent::ServerVersion { version, .. } => WatchPage { server_version: Some(version.clone()), ..page },
        WatchPageEvent::Selected { number, .. } => WatchPage { selected: *number, ..page },
        WatchPageEvent::Closed { .. } => return None,
    })
}

/// The pages after an event.
#[must_use]
pub fn reduce_watch_pages(mut pages: WatchPages, event: &WatchPageEvent) -> WatchPages {
    let tab = event.tab();
    if let WatchPageEvent::Opened { watched, memory, .. } = event {
        if !pages.contains_key(tab) {
            let memory = memory.clone().unwrap_or_else(default_memory);
            pages.insert(tab, new_page(watched.clone(), memory));
        }
        return pages;
    }
    pages.change(tab, |page| reduce_page(page, event));
    pages
}

/// Changes this part of the state.
#[must_use]
pub fn reduce_watch(pages: WatchPages, event: &WatchStateEvent) -> WatchPages {
    reduce_watch_pages(pages, event)
}
