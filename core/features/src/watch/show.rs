//! Ported from `src/features/watch/show.ts`
//! Feature: watch.show
//!
//! The Watch changes page: the change events of a collection, a database or the whole deployment as they arrive,
//! newest first. [`view`] says what the page shows from its state (`page/state.rs`); [`plan`] is what **Watch
//! changes** and Go to start: it opens the page in a page tab of the connection's group, one for each thing watched,
//! connecting the connection first when it is not connected. The stream opens by itself when the page opens
//! (`watch.stream`).

use super::page::state::{PageMessage, StreamStatus, WatchPage};
use super::pause::{is_offered as pause_offered, pause_label};
use super::resume::is_offered as resume_offered;
use super::stop::stop_button;
use super::stream::asks_before;
use super::text::{control_text, copy_text, export_text, pre_images_text, show_text};
use super::types::{EVENT_CATEGORIES, EventCategory, WatchEvent, Watched, watched_place};
use super::visible_events::{EventCounts, visible_events};
use crate::history::time::time_text::{local_clock, local_date_time};
use crate::history::types::object_of;
use datardo_shared::connection::ConnectionStateName;
use datardo_shared::engine_request::{ConnectionRequest, EngineName, EngineRequest, MongoRequest};
use datardo_shared::feature::{
    After, Answers, Context, Decided, Failure, NO_DANGER, Outcome, Plan, ReadFeature, ReadRequest, ReadStart, Reply,
    Undo, run,
};
use datardo_shared::ids::{ConnectionId, FeatureId};
use datardo_shared::json::{Json, serialize_js_number, to_json};
use datardo_shared::state::connections::{connection_state, saved_connection};
use datardo_shared::state::tabs::{TabShows, active_tab_of};
use datardo_shared::target::Target;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The page of a Watch changes tab.
pub const WATCH_PAGE: &str = "watch";

/// A control of the page: its text, its identifier with its place, the feature it starts.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct PageControl {
    /// Its text.
    pub label: String,
    /// Its identifier with its place: `watch.pause@toolbar`.
    pub element: String,
    /// The feature it starts.
    pub feature: String,
    /// The arguments it starts it with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Json>,
    /// Its tooltip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
    /// Whether it is disabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disabled: Option<bool>,
}

impl PageControl {
    fn new(label: &str, element: &str, feature: &str) -> Self {
        Self {
            label: label.to_owned(),
            element: element.to_owned(),
            feature: feature.to_owned(),
            args: None,
            tooltip: None,
            disabled: None,
        }
    }

    fn with_tooltip(self, tooltip: &str) -> Self {
        Self { tooltip: Some(tooltip.to_owned()), ..self }
    }
}

/// A type toggle: its type, its text with the count, whether it shows its change events.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct TypeToggle {
    /// Its type.
    pub r#type: EventCategory,
    /// Its text.
    pub label: String,
    /// The number of change events of the type, hidden or not.
    pub count: u64,
    /// Whether it shows its change events.
    pub on: bool,
    /// Its tooltip.
    pub tooltip: String,
    /// Its identifier with its place.
    pub element: String,
}

/// One line of the list.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EventRow {
    /// The number of the change event.
    pub number: u64,
    /// Its time, as a clock: `18:20:00`.
    pub time: String,
    /// Its date and time.
    pub time_tip: String,
    /// Its type.
    pub r#type: String,
    /// Only when a database or the deployment is watched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection: Option<String>,
    /// The `_id` of its document.
    pub id: String,
    /// **changes**.
    pub changes: String,
    /// Whether it is selected.
    pub selected: bool,
}

/// What the page shows in place of the list, or the list.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum WatchBody {
    /// A note in place of the list.
    Note {
        /// The note.
        text: String,
    },
    /// The list.
    List {
        /// The headers of the columns.
        columns: Vec<String>,
        /// The lines.
        rows: Vec<EventRow>,
    },
}

/// The toolbar of the page.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct WatchToolbar {
    /// What is watched: `shop.orders`, `shop`, **all databases**.
    pub watched: String,
    /// The state of the stream.
    pub state: String,
    /// Its controls.
    pub controls: Vec<PageControl>,
}

/// The search of the page.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct SearchBox {
    /// Its placeholder.
    pub placeholder: String,
    /// Its text.
    pub value: String,
    /// Its identifier with its place.
    pub element: String,
}

/// **Filter**.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct FilterBox {
    /// Its text.
    pub label: String,
    /// Its tooltip.
    pub tooltip: String,
    /// Its placeholder.
    pub placeholder: String,
    /// Its text typed.
    pub value: String,
    /// Its identifier with its place.
    pub element: String,
}

/// **Current document on update**.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct FullDocumentBox {
    /// Its text.
    pub label: String,
    /// Its tooltip.
    pub tooltip: String,
    /// Whether it is checked.
    pub checked: bool,
    /// Its identifier with its place.
    pub element: String,
}

/// Whether the collection records pre-images, with **Enable…** when it does not.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct PreImagesNote {
    /// Its text.
    pub text: String,
    /// Its tooltip.
    pub tooltip: String,
    /// **Enable…**, not on a read-only connection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enable: Option<PageControl>,
}

/// The filters of the page.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchFilters {
    /// The type toggles.
    pub types: Vec<TypeToggle>,
    /// The search.
    pub search: SearchBox,
    /// **Filter**.
    pub filter: FilterBox,
    /// **Current document on update**.
    pub full_document: FullDocumentBox,
    /// Whether the collection records pre-images; only when one collection is watched and it is known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pre_images: Option<PreImagesNote>,
}

/// What the page shows, from the top.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchPageView {
    /// The toolbar.
    pub toolbar: WatchToolbar,
    /// The filters.
    pub filters: WatchFilters,
    /// *6 change events*, *4 of 6 change events (5 older dropped)*.
    pub count: String,
    /// What the page says above the list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// The list, or a note in its place.
    pub body: WatchBody,
    /// The context menu of a line, and `Ctrl+C` on the selected one.
    pub line_menu: Vec<PageControl>,
    /// The number of the selected change event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<u64>,
}

/// What the page is drawn from.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WatchShowInput {
    /// The page.
    pub page: WatchPage,
    /// The name of the connection.
    pub connection_name: String,
    /// Whether the connection is read-only.
    pub read_only: bool,
    /// The version of the server, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_version: Option<String>,
    /// The time zone, in minutes east of UTC.
    #[serde(serialize_with = "serialize_js_number")]
    pub offset_minutes: f64,
}

/// The state of the stream: **Starting…**, **Watching**, **Stopped**, **Paused**, **Paused · `<n>` new**.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn state_text(page: &WatchPage) -> String {
    if page.paused {
        return if page.held.is_empty() {
            show_text::states::PAUSED.to_owned()
        } else {
            show_text::states::paused_new(page.held.len() as f64)
        };
    }
    match page.status {
        StreamStatus::Starting => show_text::states::STARTING,
        StreamStatus::Watching => show_text::states::WATCHING,
        StreamStatus::Stopped | StreamStatus::Error => show_text::states::STOPPED,
    }
    .to_owned()
}

fn controls_of(page: &WatchPage) -> Vec<PageControl> {
    let stop = stop_button(page);
    let mut controls = Vec::new();
    if pause_offered(page) {
        controls.push(
            PageControl::new(&pause_label(page), "watch.pause@toolbar", "watch.pause")
                .with_tooltip(control_text::PAUSE_TIP),
        );
    }
    controls.push(PageControl::new(&stop.label, "watch.stop@toolbar", "watch.stop").with_tooltip(&stop.tooltip));
    if resume_offered(page) {
        controls.push(
            PageControl::new(control_text::RESUME_FROM_LAST, "watch.resume@toolbar", "watch.resume")
                .with_tooltip(control_text::RESUME_FROM_LAST_TIP),
        );
    }
    controls.push(
        PageControl::new(control_text::CLEAR, "watch.clear@toolbar", "watch.clear")
            .with_tooltip(control_text::CLEAR_TIP),
    );
    controls.push(PageControl {
        disabled: page.events.is_empty().then_some(true),
        ..PageControl::new(export_text::EXPORT, "watch.export@toolbar", "watch.export")
    });
    controls
}

fn pre_images_of(input: &WatchShowInput) -> Option<PreImagesNote> {
    let page = &input.page;
    let before = input.server_version.as_deref().is_some_and(|version| !asks_before(version));
    let recorded = page.pre_images.filter(|_| page.watched.collection.is_some() && !before)?;
    if recorded {
        return Some(PreImagesNote {
            text: show_text::PRE_IMAGES.to_owned(),
            tooltip: show_text::PRE_IMAGES_TIP.to_owned(),
            enable: None,
        });
    }
    let enable =
        PageControl::new(pre_images_text::ENABLE, "watch.enable-pre-images@toolbar", "watch.enable-pre-images")
            .with_tooltip(pre_images_text::ENABLE_TIP);
    Some(PreImagesNote {
        text: show_text::NO_PRE_IMAGES.to_owned(),
        tooltip: show_text::NO_PRE_IMAGES_TIP.to_owned(),
        enable: (!input.read_only).then_some(enable),
    })
}

/// The text of a type toggle.
fn type_label(category: EventCategory) -> &'static str {
    match category {
        EventCategory::Insert => show_text::types::INSERT,
        EventCategory::Update => show_text::types::UPDATE,
        EventCategory::Replace => show_text::types::REPLACE,
        EventCategory::Delete => show_text::types::DELETE,
        EventCategory::Other => show_text::types::OTHER,
    }
}

/// The tooltip of a type toggle.
fn type_tip(category: EventCategory) -> &'static str {
    match category {
        EventCategory::Insert => show_text::type_tips::INSERT,
        EventCategory::Update => show_text::type_tips::UPDATE,
        EventCategory::Replace => show_text::type_tips::REPLACE,
        EventCategory::Delete => show_text::type_tips::DELETE,
        EventCategory::Other => show_text::type_tips::OTHER,
    }
}

fn filters_of(input: &WatchShowInput, counts: &EventCounts) -> WatchFilters {
    let page = &input.page;
    WatchFilters {
        types: EVENT_CATEGORIES
            .into_iter()
            .map(|category| TypeToggle {
                r#type: category,
                label: type_label(category).to_owned(),
                count: counts.get(category),
                on: !page.hidden_types.contains(&category),
                tooltip: type_tip(category).to_owned(),
                element: "watch.visible-events@toolbar".to_owned(),
            })
            .collect(),
        search: SearchBox {
            placeholder: show_text::SEARCH.to_owned(),
            value: page.search.clone(),
            element: "watch.visible-events@toolbar".to_owned(),
        },
        filter: FilterBox {
            label: show_text::FILTER.to_owned(),
            tooltip: show_text::FILTER_TIP.to_owned(),
            placeholder: show_text::FILTER_PLACEHOLDER.to_owned(),
            value: page.filter.clone(),
            element: "watch.stream@toolbar".to_owned(),
        },
        full_document: FullDocumentBox {
            label: show_text::FULL_DOCUMENT.to_owned(),
            tooltip: show_text::FULL_DOCUMENT_TIP.to_owned(),
            checked: page.full_document,
            element: "watch.stream@toolbar".to_owned(),
        },
        pre_images: pre_images_of(input),
    }
}

fn message_of(page: &WatchPage) -> Option<String> {
    match &page.message {
        Some(PageMessage::Standalone { text } | PageMessage::Error { text }) => Some(text.clone()),
        Some(PageMessage::Invalidated) => Some(show_text::INVALIDATED.to_owned()),
        None => None,
    }
}

fn row_of(event: &WatchEvent, input: &WatchShowInput, selected: Option<u64>) -> EventRow {
    let one_collection = input.page.watched.collection.is_some();
    EventRow {
        number: event.number,
        time: local_clock(event.time, input.offset_minutes),
        time_tip: local_date_time(event.time, input.offset_minutes),
        r#type: event.r#type.clone(),
        collection: (!one_collection).then(|| event.namespace.clone()),
        id: event.id.clone(),
        changes: event.changes.clone(),
        selected: Some(event.number) == selected,
    }
}

fn note(text: &str) -> WatchBody {
    WatchBody::Note { text: text.to_owned() }
}

fn body_of(input: &WatchShowInput, shown: &[WatchEvent], selected: Option<u64>) -> WatchBody {
    let page = &input.page;
    let standalone = matches!(page.message, Some(PageMessage::Standalone { .. }));
    if page.events.is_empty() && !standalone {
        return match page.status {
            StreamStatus::Starting => note(show_text::STARTING),
            StreamStatus::Watching => note(show_text::WAITING),
            StreamStatus::Stopped | StreamStatus::Error => note(show_text::NOT_WATCHING),
        };
    }
    if !page.events.is_empty() && shown.is_empty() {
        return note(show_text::NOTHING_MATCHES);
    }
    let one_collection = page.watched.collection.is_some();
    let mut columns = vec![show_text::columns::TIME, show_text::columns::TYPE];
    if !one_collection {
        columns.push(show_text::columns::COLLECTION);
    }
    columns.extend([show_text::columns::ID, show_text::columns::CHANGES]);
    WatchBody::List {
        columns: columns.into_iter().map(str::to_owned).collect(),
        rows: shown.iter().map(|event| row_of(event, input, selected)).collect(),
    }
}

/// Feature: watch.show — what the Watch changes page shows.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn view(input: &WatchShowInput) -> WatchPageView {
    let page = &input.page;
    let visible = visible_events(&page.events, &page.hidden_types, &page.search);
    let selected = page.selected.filter(|selected| page.events.iter().any(|event| event.number == *selected));
    let count = if page.dropped > 0 {
        format!("{} {}", visible.count, show_text::dropped(page.dropped as f64))
    } else {
        visible.count.clone()
    };
    let copy_shown = PageControl {
        args: Some(json!({ "shown": true })),
        ..PageControl::new(copy_text::COPY_SHOWN, "watch.copy-events@item-menu", "watch.copy-events")
    };
    WatchPageView {
        toolbar: WatchToolbar {
            watched: watched_place(&page.watched).unwrap_or_else(|| show_text::ALL_DATABASES.to_owned()),
            state: state_text(page),
            controls: controls_of(page),
        },
        filters: filters_of(input, &visible.counts),
        count,
        message: message_of(page),
        body: body_of(input, &visible.shown, selected),
        line_menu: vec![
            PageControl::new(copy_text::COPY_EVENT, "watch.copy-events@item-menu", "watch.copy-events"),
            copy_shown,
            PageControl::new(copy_text::COPY_EVENT, "watch.copy-events@list", "watch.copy-events"),
        ],
        selected,
    }
}

/// The title of the tab: **Watch: `<collection>`**, **Watch: `<database>`** or **Watch: `<connection>`**.
#[must_use]
pub fn watch_title(watched: &Watched, connection_name: &str) -> String {
    show_text::tab_title(watched.collection.as_deref().or(watched.database.as_deref()).unwrap_or(connection_name))
}

/// What the page's tab shows: one tab for each thing watched.
#[must_use]
pub fn watch_shows(watched: &Watched, connection_name: &str) -> TabShows {
    TabShows::Page {
        connection: ConnectionId::from(watched.connection.as_str()),
        title: watch_title(watched, connection_name),
        page: WATCH_PAGE.to_owned(),
        database: watched.database.clone(),
        of: watched.collection.clone().map(|collection| vec![collection]),
    }
}

/// What a tab's shows says is watched, for Go to: its collection, or its database; not a view's collection.
fn watched_of_tab(shows: &TabShows) -> Option<Watched> {
    let watched = |connection: &ConnectionId, database: Option<&String>, collection: Option<&String>| Watched {
        connection: connection.as_str().to_owned(),
        database: database.cloned(),
        collection: collection.cloned(),
    };
    match shows {
        TabShows::Collection { connection, database, collection, view } => {
            let collection = if *view == Some(true) { None } else { Some(collection) };
            Some(watched(connection, Some(database), collection))
        }
        TabShows::Document { connection, database, collection, .. } => {
            Some(watched(connection, Some(database), Some(collection)))
        }
        TabShows::Page { connection, page, database, of, .. } => {
            let Some(database) = database else {
                return Some(watched(connection, None, None));
            };
            let collection = if page == WATCH_PAGE { of.as_ref().and_then(|of| of.first()) } else { None };
            Some(watched(connection, Some(database), collection))
        }
        _ => None,
    }
}

/// What is watched, from the target: a collection, a database, a connection; for Go to, the active tab's.
#[must_use]
pub fn watched_of(context: &Context) -> Option<Watched> {
    let of = |connection: &ConnectionId, database: Option<&String>, collection: Option<&String>| Watched {
        connection: connection.as_str().to_owned(),
        database: database.cloned(),
        collection: collection.cloned(),
    };
    match &context.target {
        Target::Collection { connection, database, collection } => {
            return Some(of(connection, Some(database), Some(collection)));
        }
        Target::Database { connection, database } => return Some(of(connection, Some(database), None)),
        Target::Connection { connection } => return Some(of(connection, None, None)),
        Target::App | Target::Tab { .. } => {}
        _ => return None,
    }
    active_tab_of(&context.state.tabs)
        .and_then(|active| watched_of_tab(&active.shows))
        .or_else(|| context.state.nav.current.as_ref().map(|current| of(current, None, None)))
}

/// Feature: watch.show — opens the page of what is watched, connecting the connection first when it is not.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, _answers: &Answers) -> Decided<Outcome> {
    let watched = watched_of(context);
    let saved = watched.as_ref().and_then(|watched| {
        saved_connection(&context.state.connections, &ConnectionId::from(watched.connection.as_str()))
    });
    let mut after = Vec::new();
    if let (Some(watched), Some(saved)) = (&watched, saved.filter(|saved| saved.saved.engine == EngineName::Mongodb)) {
        let connection = saved.saved.id.clone();
        let target = Target::Connection { connection: connection.clone() };
        if connection_state(&context.state.connections, &connection) != ConnectionStateName::Connected {
            after.push(After::Start {
                feature: FeatureId::from("connection.connect"),
                target: target.clone(),
                args: None,
            });
        }
        let shows = watch_shows(watched, &saved.saved.name);
        after.push(After::Start {
            feature: FeatureId::from("tab.open"),
            target,
            args: Some(json!({ "shows": to_json(&shows) })),
        });
    }
    Ok(run(Plan {
        title: show_text::COMMAND.to_owned(),
        steps: vec![],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: control_text::NOTHING_WRITTEN.to_owned() },
        publishes: false,
        after,
    }))
}

/// The identifier of the read of whether the watched collection records pre-images.
pub const PRE_IMAGES_READ_ID: &str = "watch.show:pre-images";

/// `db.getSiblingDB("shop").getCollectionInfos({ name: "orders" })`.
#[must_use]
pub fn pre_images_request(database: &str, collection: &str) -> MongoRequest {
    MongoRequest {
        database: database.to_owned(),
        collection: None,
        method: "listCollections".to_owned(),
        arguments: vec![json!({ "name": collection }), json!({ "nameOnly": false })],
        limit: None,
        time_limit_ms: None,
        session: None,
    }
}

/// Whether the collection records pre-images: `options.changeStreamPreAndPostImages.enabled` of the first collection
/// of the reply of `listCollections`.
#[must_use]
pub fn records_pre_images(reply: Option<&Json>) -> bool {
    let info = reply.and_then(Json::as_array).and_then(|list| list.first());
    let options = object_of(object_of(info).get("options"));
    object_of(options.get("changeStreamPreAndPostImages")).get("enabled") == Some(&Json::Bool(true))
}

fn pre_images_read_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    let fields = object_of(Some(args));
    let text = |key: &str| fields.get(key).and_then(Json::as_str);
    let (Some(connection), Some(database), Some(collection)) =
        (text("connection"), text("database"), text("collection"))
    else {
        return Err(Failure::new("watch.show:pre-images needs a collection."));
    };
    Ok(ReadStart::Request(ReadRequest::Engine {
        requests: vec![ConnectionRequest {
            connection: ConnectionId::from(connection),
            request: EngineRequest::Mongodb(pre_images_request(database, collection)),
        }],
        failed_requests: None,
    }))
}

fn pre_images_read_parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(Json::Bool(records_pre_images(replies.first().map(Reply::to_json).as_ref())))
}

/// `watch.show:pre-images`: started with `{ connection, database, collection }`; answers whether the collection
/// records pre-images.
pub const PRE_IMAGES_READ: ReadFeature = ReadFeature {
    id: "watch.show:pre-images",
    request: pre_images_read_request,
    parse: pre_images_read_parse,
    after: None,
};

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]
mod tests {
    mod watch_show {
        use super::super::*;
        use crate::connection::testing::{assert_match, context_of, from_json};
        use crate::history::testing::mongo_state;
        use crate::watch::page::state::{WatchPageEvent, WatchPages, reduce_watch_pages};
        use crate::watch::testing::{
            TAB, change_event_of, orders, outcome_json, page_of_watched, page_with, typescript_outcome,
        };
        use datardo_shared::state::tabs::Tab;

        fn plan_of(outcome: Outcome) -> Plan {
            match outcome {
                Outcome::Run { plan } => *plan,
                other => panic!("Expected a plan, got {other:?}"),
            }
        }

        fn input(page: WatchPage) -> WatchShowInput {
            WatchShowInput {
                page,
                connection_name: "Local".to_owned(),
                read_only: false,
                server_version: Some("8.2.5".to_owned()),
                offset_minutes: 0.0,
            }
        }

        fn watching(more: &Json) -> WatchPage {
            let mut fields = json!({ "status": "watching" });
            fields.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            page_with(&fields)
        }

        fn events(numbers: &[u64]) -> Json {
            to_json(&numbers.iter().map(|number| change_event_of(*number, "insert", &json!({}))).collect::<Vec<_>>())
        }

        fn rows(view: &WatchPageView) -> Vec<EventRow> {
            match &view.body {
                WatchBody::List { rows, .. } => rows.clone(),
                WatchBody::Note { .. } => vec![],
            }
        }

        fn local_on(collection: Option<&str>) -> Target {
            let connection = ConnectionId::from("c-local");
            match collection {
                Some(collection) => {
                    Target::Collection { connection, database: "shop".to_owned(), collection: collection.to_owned() }
                }
                None => Target::Connection { connection },
            }
        }

        #[test]
        fn opens_the_tab_watch_orders_which_says_watching_and_waits_for_changes() {
            let outcome =
                plan(&context_of("watch.show", mongo_state("replica-set"), local_on(Some("orders"))), &Answers::new())
                    .unwrap();
            assert_eq!(outcome_json(&outcome), typescript_outcome("show orders"));
            let opened = plan_of(outcome);
            assert_eq!(
                to_json(&opened.after),
                json!([{
                    "kind": "start",
                    "feature": "tab.open",
                    "target": { "kind": "connection", "connection": "c-local" },
                    "args": {
                        "shows": {
                            "kind": "page",
                            "connection": "c-local",
                            "page": "watch",
                            "title": "Watch: orders",
                            "database": "shop",
                            "of": ["orders"],
                        },
                    },
                }])
            );
            let outcome =
                plan(&context_of("watch.show", mongo_state("unknown"), local_on(Some("orders"))), &Answers::new())
                    .unwrap();
            assert_eq!(outcome_json(&outcome), typescript_outcome("show not connected"));
            let not_connected = plan_of(outcome);
            assert_eq!(
                to_json(&not_connected.after[0]),
                json!({
                    "kind": "start",
                    "feature": "connection.connect",
                    "target": { "kind": "connection", "connection": "c-local" },
                })
            );
            let page = view(&input(watching(&json!({}))));
            assert_match(&to_json(&page.toolbar), &json!({ "watched": "shop.orders", "state": "Watching" }));
            assert_eq!(
                to_json(&page.body),
                json!({
                    "kind": "note",
                    "text": "Waiting for changes… Insert, update or delete a document to see it here.",
                })
            );
        }

        #[test]
        fn lists_a_new_insert_at_the_top_with_its_id_and_its_document() {
            let page = view(&input(watching(&json!({ "events": events(&[1, 2]) }))));
            let rows = rows(&page);
            assert_match(
                &to_json(&rows[0]),
                &json!({ "number": 2, "type": "insert", "id": "2", "changes": "{ _id: 2, status: \"new\" }" }),
            );
            assert_eq!(rows[0].collection, None);
            let WatchBody::List { columns, .. } = &page.body else {
                panic!("Expected the list.");
            };
            assert_eq!(columns, &["time", "type", "_id", "changes"]);
            assert_eq!(page.count, "2 change events");
        }

        #[test]
        fn shows_the_collection_column_when_a_database_is_watched_and_all_databases_for_the_deployment() {
            let database = Watched { collection: None, ..orders() };
            let page =
                view(&input(page_of_watched(&json!({ "status": "watching", "events": events(&[1]) }), database)));
            assert_eq!(rows(&page)[0].collection.as_deref(), Some("shop.orders"));
            let deployment = Watched { database: None, collection: None, ..orders() };
            assert_eq!(view(&input(page_of_watched(&json!({}), deployment))).toolbar.watched, "all databases");
            let outcome =
                plan(&context_of("watch.show", mongo_state("replica-set"), local_on(None)), &Answers::new()).unwrap();
            assert_eq!(outcome_json(&outcome), typescript_outcome("show deployment"));
            let opened = plan_of(outcome);
            assert_match(
                &to_json(opened.after.last().unwrap()),
                &json!({ "args": { "shows": { "title": "Watch: Local", "page": "watch" } } }),
            );
        }

        #[test]
        fn says_the_message_of_a_standalone_server_above_an_empty_list() {
            let message = "Change streams need a replica set or a sharded cluster: this server is a standalone. (A single-node replica set is enough, e.g. mongod --replSet rs0 and rs.initiate().)";
            let page = view(&input(page_with(
                &json!({ "status": "error", "message": { "kind": "standalone", "text": message } }),
            )));
            assert_eq!(page.message.as_deref(), Some(message));
            assert_match(&to_json(&page.body), &json!({ "kind": "list", "rows": [] }));
        }

        #[test]
        fn says_the_stream_was_invalidated_after_a_drop_with_start_from_the_last_change() {
            let mut pages = reduce_watch_pages(
                WatchPages::new(),
                &WatchPageEvent::Opened { tab: TAB.to_owned(), watched: orders(), memory: None },
            );
            pages = reduce_watch_pages(pages, &WatchPageEvent::Starting { tab: TAB.to_owned() });
            pages = reduce_watch_pages(
                pages,
                &WatchPageEvent::Received {
                    tab: TAB.to_owned(),
                    events: vec![change_event_of(1, "drop", &json!({})), change_event_of(2, "invalidate", &json!({}))],
                    resume_token: None,
                    invalidated: true,
                },
            );
            let page = view(&input(pages.get(TAB).unwrap().clone()));
            assert_eq!(
                page.message.as_deref(),
                Some("The stream was invalidated: the collection or database was dropped or renamed.")
            );
            assert_eq!(page.toolbar.state, "Stopped");
            let labels: Vec<&str> = page.toolbar.controls.iter().map(|control| control.label.as_str()).collect();
            assert_eq!(labels, ["Start", "Start from the last change", "Clear", "Export…"]);
        }

        #[test]
        fn shows_the_states_the_toggles_the_count_and_the_dropped() {
            assert_eq!(
                to_json(&view(&input(page_with(&json!({ "status": "starting" })))).body),
                json!({ "kind": "note", "text": "Starting the change stream…" })
            );
            assert_eq!(
                to_json(&view(&input(page_with(&json!({})))).body),
                json!({ "kind": "note", "text": "Not watching. Press Start." })
            );
            let hidden =
                view(&input(watching(&json!({ "events": events(&[1]), "hiddenTypes": ["insert"], "dropped": 5 }))));
            assert_eq!(
                to_json(&hidden.body),
                json!({ "kind": "note", "text": "No change event matches the filters." })
            );
            assert_eq!(hidden.count, "0 of 1 change event (5 older dropped)");
            assert_match(
                &to_json(&hidden.filters.types[0]),
                &json!({ "label": "insert", "count": 1, "on": false, "tooltip": "Show the insert events" }),
            );
            let paused = view(&input(watching(&json!({ "paused": true, "held": events(&[1]) }))));
            assert_eq!(paused.toolbar.state, "Paused · 1 new");
            assert_eq!(paused.toolbar.controls[0].label, "Resume (1)");
        }

        #[test]
        fn shows_whether_the_collection_records_pre_images_with_enable_but_not_on_a_read_only_connection() {
            let not_recorded = view(&input(page_with(&json!({ "preImages": false }))));
            assert_match(
                &to_json(&not_recorded.filters.pre_images),
                &json!({ "text": "Values before a change: not recorded", "enable": { "label": "Enable…" } }),
            );
            let read_only = WatchShowInput { read_only: true, ..input(page_with(&json!({ "preImages": false }))) };
            assert_eq!(view(&read_only).filters.pre_images.unwrap().enable, None);
            let recorded = view(&input(page_with(&json!({ "preImages": true }))));
            assert_eq!(recorded.filters.pre_images.unwrap().text, "Pre-images recorded");
            let old = WatchShowInput {
                server_version: Some("5.0.24".to_owned()),
                ..input(page_with(&json!({ "preImages": false })))
            };
            assert_eq!(view(&old).filters.pre_images, None);
            let database = page_of_watched(&json!({ "preImages": false }), Watched { collection: None, ..orders() });
            assert_eq!(view(&input(database)).filters.pre_images, None);
        }

        #[test]
        fn opens_nothing_on_a_view_go_to_on_its_tab_watches_its_database() {
            let mut state = mongo_state("replica-set");
            let tab: Tab = from_json(json!({
                "id": TAB,
                "shows": {
                    "kind": "collection",
                    "connection": "c-local",
                    "database": "shop",
                    "collection": "big_orders",
                    "view": true,
                },
                "lastActive": 1,
                "loaded": true,
            }));
            state.tabs.tabs = vec![tab];
            state.tabs.active = Some(datardo_shared::ids::TabId::from(TAB));
            let opened = plan_of(plan(&context_of("watch.show", state, Target::App), &Answers::new()).unwrap());
            assert_match(
                &to_json(opened.after.last().unwrap()),
                &json!({ "args": { "shows": { "title": "Watch: shop", "database": "shop" } } }),
            );
        }
    }
}
