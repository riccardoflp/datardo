//! Ported from `src/features/pubsub/show.ts`
//! Feature: pubsub.show
//!
//! The Pub/Sub page of a Redis connection, one page tab per connection: the toolbar, the state on one line with the
//! counts, the lists **Subscriptions** and **Active channels** at the left, and the list of messages. `view` says what
//! the toolbar, the state, the banner and the status line show; the lists are the views of their own cards. `plan` is
//! what **Pub/Sub** of the tree island and Go to start: it opens the tab, connecting the connection first.

use super::clear::is_clear_offered;
use super::filter::{counts_text, is_filtering, message_count, shown_messages};
use super::keep::empty_kept;
use super::pause::{is_pause_offered, pause_label};
use super::reconnect::{banner_of, seconds_to_retry};
use super::subscribe::{SUBSCRIPTIONS_MOST, name_kind_value};
use super::subscriptions::MenuEntry;
use super::text;
use super::types::{
    MessageFilter, NameKind, OplogLink, PageConnection, PubSubPage, Subscription, name_text, named, named_subscription,
    opened_page, page_connection_of, start_args, subscription_args,
};
use datardo_shared::connection::ConnectionStateName;
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{After, Answers, AppStep, Context, Decided, NO_DANGER, Outcome, Plan, Step, Undo, run};
use datardo_shared::ids::{ConnectionId, FeatureId};
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::connections::{connection_state, saved_connection};
use datardo_shared::state::tabs::TabShows;
use datardo_shared::target::Target;
use serde::Serialize;
use serde_json::json;

/// The tab of the Pub/Sub page of a connection.
#[must_use]
pub fn pubsub_tab(connection: &ConnectionId) -> TabShows {
    TabShows::Page {
        connection: connection.clone(),
        title: text::show::TITLE.to_owned(),
        page: "pubsub".to_owned(),
        database: None,
        of: None,
    }
}

/// A MongoDB connection linked to the page's connection, for **Events of**.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct LinkedConnection {
    /// Its identifier.
    pub id: ConnectionId,
    /// Its name.
    pub name: String,
}

/// What the page is drawn from.
#[derive(Clone, PartialEq, Debug)]
pub struct ShowInput<'a> {
    /// The page.
    pub page: &'a PubSubPage,
    /// The name of its connection.
    pub connection_name: String,
    /// Whether its connection is read-only.
    pub read_only: bool,
    /// The MongoDB connections linked to this one; **Events of** is shown when there is one.
    pub linked: Vec<LinkedConnection>,
    /// *Local has no channel prefix: …*, when the events of a connection with no prefix are shown.
    pub no_prefix: Option<String>,
    /// The time.
    pub now: f64,
}

/// A control of the toolbar.
#[derive(Clone, PartialEq, Debug, Default, Serialize)]
pub struct ToolbarControl {
    /// What it starts.
    #[serde(flatten)]
    pub entry: MenuEntry,
    /// Its tooltip.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
}

/// A kind beside the field **Channel or pattern**.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct NameKindChoice {
    /// The kind.
    pub kind: NameKind,
    /// Its label.
    pub label: String,
    /// Whether it is chosen.
    pub chosen: bool,
}

/// The field **Channel or pattern**, its kinds and **Subscribe**.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct NameControls {
    /// The label of the field.
    pub label: String,
    /// The kinds.
    pub kinds: Vec<NameKindChoice>,
    /// **Subscribe**.
    pub subscribe: ToolbarControl,
}

/// The field **Filter messages**.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct FilterControl {
    /// What it starts.
    #[serde(flatten)]
    pub control: ToolbarControl,
    /// The text typed.
    pub value: String,
    /// The subscription chosen by **Show only its messages**.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mark: Option<String>,
}

/// A choice of **Events of**.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct EventsOfChoice {
    /// Its label.
    pub label: String,
    /// The MongoDB connection, but for **Off**.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connection: Option<ConnectionId>,
    /// Whether it is chosen.
    pub chosen: bool,
}

/// **Events of**.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct EventsOfControl {
    /// What it starts.
    #[serde(flatten)]
    pub control: ToolbarControl,
    /// Its choices.
    pub choices: Vec<EventsOfChoice>,
}

/// The toolbar.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Toolbar {
    /// The field, its kinds and **Subscribe**.
    pub name: NameControls,
    /// **Pause** or **Resume**.
    pub pause: ToolbarControl,
    /// **Clear**.
    pub clear: ToolbarControl,
    /// **Filter messages**.
    pub filter: FilterControl,
    /// **Events of**, with a linked MongoDB connection.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub events_of: Option<EventsOfControl>,
    /// **Export…**
    pub export: ToolbarControl,
    /// **Publish…**
    pub publish: ToolbarControl,
}

/// The banner of `pubsub.reconnect`.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct Banner {
    /// Its lines.
    pub lines: Vec<String>,
    /// **Reconnect now**.
    pub reconnect: ToolbarControl,
}

/// What the page shows around its lists.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShowView {
    /// **Pub/Sub**.
    pub title: String,
    /// The toolbar.
    pub toolbar: Toolbar,
    /// **● Listening**, **❚❚ Paused · 42 new**, **■ Disconnected · trying again in 4 s**…
    pub state: String,
    /// *3 subscriptions · 1,204 messages*
    pub counts: String,
    /// The banner of `pubsub.reconnect`, with **Reconnect now**, while disconnected.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub banner: Option<Banner>,
    /// **Connect**, when the user disconnected the saved connection.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connect: Option<ToolbarControl>,
    /// The sentence over the list.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notice: Option<String>,
    /// **Read-only** on the status line, for a read-only connection.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_only: Option<String>,
    /// *37 of 1,204 messages*, on the status line.
    pub status_line: String,
    /// The inspector island is hidden while no row is selected.
    pub inspector: bool,
}

/// The state on one line.
#[must_use]
pub fn state_text(page: &PubSubPage, now: f64) -> String {
    match page.fields.page_connection {
        PageConnection::Connecting => return text::show::CONNECTING.to_owned(),
        PageConnection::Disconnected => {
            return seconds_to_retry(page, now)
                .map_or_else(|| text::show::DISCONNECTED.to_owned(), text::show::retrying_in);
        }
        PageConnection::NotConnected => return text::show::NOT_CONNECTED.to_owned(),
        PageConnection::Closed | PageConnection::Open => {}
    }
    if page.fields.subscriptions.is_empty() {
        return text::show::NOT_SUBSCRIBED.to_owned();
    }
    if !page.kept.paused {
        return text::show::LISTENING.to_owned();
    }
    if page.kept.held.is_empty() {
        text::show::PAUSED.to_owned()
    } else {
        text::show::paused_new(page.kept.held.len() as f64)
    }
}

fn control(label: &str, feature: &str, element: &str) -> ToolbarControl {
    ToolbarControl { entry: MenuEntry::starts(label, feature, Some(element), None), tooltip: None }
}

fn name_controls(page: &PubSubPage) -> NameControls {
    let kinds = [
        (NameKind::Auto, text::show::kinds::AUTO),
        (NameKind::Channel, text::show::kinds::CHANNEL),
        (NameKind::Pattern, text::show::kinds::PATTERN),
    ];
    NameControls {
        label: text::show::NAME_FIELD.to_owned(),
        kinds: kinds
            .iter()
            .map(|(kind, label)| NameKindChoice {
                kind: *kind,
                label: (*label).to_owned(),
                chosen: *kind == page.fields.name_kind,
            })
            .collect(),
        subscribe: control(text::show::SUBSCRIBE, "pubsub.subscribe", "pubsub.subscribe@toolbar"),
    }
}

fn events_of_control(input: &ShowInput<'_>) -> EventsOfControl {
    let chosen = input.page.fields.events_of.as_ref();
    let mut choices =
        vec![EventsOfChoice { label: text::show::OFF.to_owned(), connection: None, chosen: chosen.is_none() }];
    choices.extend(input.linked.iter().map(|each| EventsOfChoice {
        label: each.name.clone(),
        connection: Some(each.id.clone()),
        chosen: Some(&each.id) == chosen,
    }));
    EventsOfControl {
        control: control(text::show::EVENTS_OF, "pubsub.follow-oplog", "pubsub.follow-oplog@toolbar"),
        choices,
    }
}

/// The control, disabled with an empty tooltip when it is not offered.
fn offered(mut control: ToolbarControl, is_offered: bool) -> ToolbarControl {
    if !is_offered {
        control.entry.disabled = Some(String::new());
    }
    control
}

fn toolbar_of(input: &ShowInput<'_>) -> Toolbar {
    let page = input.page;
    let mut pause = control(&pause_label(page), "pubsub.pause", "pubsub.pause@toolbar");
    if page.kept.paused {
        pause.entry.args = Some(json!("resume"));
    }
    let mut publish = control(text::show::PUBLISH, "pubsub.publish", "pubsub.publish@toolbar");
    if input.read_only {
        publish.entry.disabled = Some(text::show::read_only_publish(&input.connection_name));
    }
    Toolbar {
        name: name_controls(page),
        pause: offered(pause, is_pause_offered(page)),
        clear: offered(
            ToolbarControl {
                tooltip: Some(text::clear::TOOLTIP.to_owned()),
                ..control(text::clear::CLEAR, "pubsub.clear", "pubsub.clear@toolbar")
            },
            is_clear_offered(page),
        ),
        filter: FilterControl {
            control: control(text::show::FILTER, "pubsub.filter", "pubsub.filter@toolbar"),
            value: page.fields.filter.text.clone(),
            mark: page.fields.filter.subscription.as_ref().map(|chosen| name_text(chosen.name.as_slice())),
        },
        events_of: (!input.linked.is_empty()).then(|| events_of_control(input)),
        export: offered(
            control(text::show::EXPORT, "pubsub.export", "pubsub.export@toolbar"),
            message_count(&page.kept.listed) > 0,
        ),
        publish,
    }
}

fn banner_part(page: &PubSubPage) -> (Option<Banner>, Option<ToolbarControl>) {
    if page.fields.page_connection == PageConnection::NotConnected {
        let connect = ToolbarControl {
            entry: MenuEntry::starts(text::show::CONNECT, "connection.connect", None, None),
            tooltip: None,
        };
        return (None, Some(connect));
    }
    let lines = if page.fields.page_connection == PageConnection::Disconnected { banner_of(page) } else { None };
    let banner = lines.map(|lines| Banner {
        lines,
        reconnect: control(text::reconnect::RECONNECT_NOW, "pubsub.reconnect", "pubsub.reconnect@toolbar"),
    });
    (banner, None)
}

/// Feature: pubsub.show — what the Pub/Sub page shows around its lists.
#[must_use]
pub fn view(input: &ShowInput<'_>) -> ShowView {
    let page = input.page;
    let all = message_count(&page.kept.listed);
    let shown = message_count(&shown_messages(&page.kept.listed, &page.fields.filter));
    let (banner, connect) = banner_part(page);
    ShowView {
        title: text::show::TITLE.to_owned(),
        toolbar: toolbar_of(input),
        state: state_text(page, input.now),
        counts: text::show::counts(page.fields.subscriptions.len() as f64, &counts_text(all, all, false)),
        banner,
        connect,
        notice: input.no_prefix.clone(),
        read_only: input.read_only.then(|| text::show::READ_ONLY.to_owned()),
        status_line: counts_text(shown, all, is_filtering(&page.fields.filter)),
        inspector: page.fields.inspected.is_some(),
    }
}

/// Whether **Pub/Sub** is offered: the connection is a Redis connection.
#[must_use]
pub fn is_offered(context: &Context, connection: &ConnectionId) -> bool {
    saved_connection(&context.state.connections, connection)
        .is_some_and(|saved| saved.saved.engine == EngineName::Redis)
}

/// What the tab keeps of the page (`tab.restore`): the subscriptions, the kind of the field, the filter, **Events of**
/// and the channel published to last, as text by name. The messages and the pause are not kept.
#[must_use]
pub fn page_choices(page: &PubSubPage) -> JsonObject {
    let subscriptions: Vec<Json> =
        page.fields.subscriptions.iter().map(|each| subscription_args(&named(each))).collect();
    let mut choices = JsonObject::new();
    choices.insert("subscriptions".to_owned(), Json::from(Json::Array(subscriptions).to_string()));
    choices.insert("nameKind".to_owned(), Json::from(name_kind_value(page.fields.name_kind)));
    choices.insert("filter".to_owned(), Json::from(page.fields.filter.text.as_str()));
    if let Some(marked) = &page.fields.filter.subscription {
        choices.insert("filterSubscription".to_owned(), Json::from(subscription_args(marked).to_string()));
    }
    if let Some(events_of) = &page.fields.events_of {
        choices.insert("eventsOf".to_owned(), Json::from(events_of.as_str()));
    }
    if let Some(last) = &page.fields.last_channel {
        choices.insert("lastChannel".to_owned(), Json::from(last.as_str()));
    }
    choices
}

/// What the tab kept, read back; none when it cannot be read: the page starts without it.
fn parsed(text: Option<&str>) -> Option<Json> {
    serde_json::from_str(text?).ok()
}

fn name_kind_of(value: Option<&Json>) -> NameKind {
    match value.and_then(Json::as_str) {
        Some("channel") => NameKind::Channel,
        Some("pattern") => NameKind::Pattern,
        _ => NameKind::Auto,
    }
}

/// The kind of the field and the filter, as the tab kept them or the page asks to keep them.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChoicesAsked {
    /// The kind beside the field.
    pub name_kind: NameKind,
    /// The filter.
    pub filter: MessageFilter,
}

/// The kind of the field and the filter, from what the tab kept or what the page asks to keep.
#[must_use]
pub fn choices_asked(choices: &JsonObject) -> Option<ChoicesAsked> {
    if !choices.contains_key("nameKind") && !choices.contains_key("filter") {
        return None;
    }
    let kept = choices.get("filterSubscription");
    let marked = match kept {
        Some(Json::String(text)) => named_subscription(parsed(Some(text)).as_ref()),
        other => named_subscription(other),
    };
    let text = choices.get("filter").and_then(Json::as_str).unwrap_or("").to_owned();
    Some(ChoicesAsked {
        name_kind: name_kind_of(choices.get("nameKind")),
        filter: MessageFilter { text, subscription: marked },
    })
}

/// The page of a tab opened or restored, from what the tab kept: its subscriptions, not answered yet; no message; not
/// paused. `link` is that of the MongoDB connection of **Events of**, when it is still linked.
#[must_use]
pub fn restored_page(
    connection: ConnectionId,
    choices: &JsonObject,
    offset_minutes: i64,
    link: Option<&OplogLink>,
) -> PubSubPage {
    let listed = parsed(choices.get("subscriptions").and_then(Json::as_str));
    let subscriptions: Vec<Subscription> = listed
        .as_ref()
        .and_then(Json::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|each| named_subscription(Some(each)))
                .map(|named| Subscription { kind: named.kind, name: named.name, answered: false, received: 0 })
                .take(SUBSCRIPTIONS_MOST)
                .collect()
        })
        .unwrap_or_default();
    let mut page = opened_page(connection, offset_minutes);
    page.fields.subscriptions = subscriptions;
    if let Some(asked) = choices_asked(choices) {
        page.fields.name_kind = asked.name_kind;
        page.fields.filter = asked.filter;
    }
    if link.is_some()
        && let Some(events_of) = choices.get("eventsOf").and_then(Json::as_str)
    {
        page.fields.events_of = Some(ConnectionId::from(events_of));
    }
    if let Some(last) = choices.get("lastChannel").and_then(Json::as_str) {
        page.fields.last_channel = Some(last.to_owned());
    }
    page.kept = datardo_shared::state::pubsub::Kept { link: link.cloned(), ..empty_kept() };
    page
}

/// The fields of `choices` as an object spreads them: an array by its indexes.
fn spread(choices: &Json) -> JsonObject {
    match choices {
        Json::Object(fields) => fields.clone(),
        Json::Array(items) => items.iter().enumerate().map(|(index, item)| (index.to_string(), item.clone())).collect(),
        _ => JsonObject::new(),
    }
}

/// `{ choices }` from the page: the app step that keeps the kind of the field and the filter with the tab.
fn choices_plan(context: &Context, choices: &Json) -> Outcome {
    let id = page_connection_of(context);
    let connection = id.as_ref().and_then(|id| saved_connection(&context.state.connections, id));
    let steps = connection
        .map(|connection| {
            let mut args = JsonObject::new();
            args.insert("connection".to_owned(), Json::from(connection.saved.id.as_str()));
            for (key, value) in spread(choices) {
                args.insert(key, value);
            }
            vec![Step::App(AppStep {
                text: text::show::keep_step(&connection.saved.name),
                on_failure: None,
                group: None,
                action: "pubsub.choices".to_owned(),
                args: Json::Object(args),
            })]
        })
        .unwrap_or_default();
    run(Plan {
        title: text::show::TITLE.to_owned(),
        steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::show::NOTHING_WRITTEN.to_owned() },
        publishes: false,
        after: vec![],
    })
}

/// Feature: pubsub.show — opens the Pub/Sub tab of the Redis connection, connecting it first when it is not. The page
/// starts it with `{ choices }` when the kind of the field or the filter changes, so that they are kept with the tab.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    if let Some(choices) =
        start_args(answers).get("choices").filter(|choices| choices.is_object() || choices.is_array())
    {
        return Ok(choices_plan(context, choices));
    }
    let id = page_connection_of(context);
    let connection = id.as_ref().and_then(|id| saved_connection(&context.state.connections, id));
    let mut after = Vec::new();
    if let Some(connection) = connection.filter(|connection| connection.saved.engine == EngineName::Redis) {
        let target = Target::Connection { connection: connection.saved.id.clone() };
        if connection_state(&context.state.connections, &connection.saved.id) != ConnectionStateName::Connected {
            after.push(After::Start {
                feature: FeatureId::from("connection.connect"),
                target: target.clone(),
                args: None,
            });
        }
        after.push(After::Start {
            feature: FeatureId::from("tab.open"),
            target,
            args: Some(json!({ "shows": pubsub_tab(&connection.saved.id) })),
        });
    }
    Ok(run(Plan {
        title: text::show::TITLE.to_owned(),
        steps: vec![],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::show::NOTHING_WRITTEN.to_owned() },
        publishes: false,
        after,
    }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::pubsub::keep::messages_after;
    use crate::pubsub::messages::{MessagesInput, view as messages};
    use crate::pubsub::pause::paused_page;
    use crate::pubsub::testing::{
        NOW, OFFSET, app_link, arrived, bytes, cache_local, cache_production, kept_with, local, page_of, page_on,
        plan_of, pubsub_context, pubsub_state, pubsub_state_with, step_texts, subscribed_page,
    };
    use crate::pubsub::types::{NamedSubscription, SubscriptionKind};
    use datardo_shared::feature::first_answers;
    use datardo_shared::json::to_json;

    fn subscribed(kind: SubscriptionKind, name: &str, received: u64) -> Subscription {
        Subscription { kind, name: bytes(name), answered: true, received }
    }

    fn orders() -> Subscription {
        subscribed(SubscriptionKind::Channel, "orders", 0)
    }

    fn news() -> Subscription {
        subscribed(SubscriptionKind::Pattern, "news:*", 0)
    }

    fn input(page: &PubSubPage) -> ShowInput<'_> {
        ShowInput {
            page,
            connection_name: "Cache local".into(),
            read_only: false,
            linked: vec![],
            no_prefix: None,
            now: NOW,
        }
    }

    fn shown(page: &PubSubPage) -> ShowView {
        view(&input(page))
    }

    fn page_with(connection: PageConnection, subscriptions: Vec<Subscription>) -> PubSubPage {
        let mut page = page_of();
        page.fields.page_connection = connection;
        page.fields.subscriptions = subscriptions;
        page
    }

    fn start_features(after: &[After]) -> Vec<String> {
        after
            .iter()
            .map(|after| match after {
                After::Start { feature, .. } => feature.as_str().to_owned(),
                other => panic!("{other:?}"),
            })
            .collect()
    }

    mod pubsub_show {
        use super::*;

        #[test]
        fn opens_one_tab_titled_pub_sub_in_cache_local_s_group_which_tab_open_makes_active_when_it_is_open_already() {
            let planned =
                plan_of(plan(&pubsub_context("pubsub.show", pubsub_state(vec![]), &cache_local()), &Answers::new()));
            assert!(planned.steps.is_empty());
            assert_eq!(
                to_json(&planned.after),
                json!([{
                    "kind": "start",
                    "feature": "tab.open",
                    "target": { "kind": "connection", "connection": "c-cache" },
                    "args": { "shows": to_json(&pubsub_tab(&cache_local().saved.id)) },
                }])
            );
            assert_eq!(
                to_json(&pubsub_tab(&cache_local().saved.id)),
                json!({ "kind": "page", "connection": "c-cache", "page": "pubsub", "title": "Pub/Sub" })
            );
        }

        #[test]
        fn connects_cache_local_first_when_it_is_not_connected() {
            let state = pubsub_state_with(vec![], vec![cache_local()], &["c-cache"]);
            let planned = plan_of(plan(&pubsub_context("pubsub.show", state, &cache_local()), &Answers::new()));
            assert_eq!(start_features(&planned.after), vec!["connection.connect", "tab.open"]);
        }

        #[test]
        fn is_not_offered_with_a_mongodb_connection_current_and_opens_nothing_there() {
            let context = pubsub_context("pubsub.show", pubsub_state(vec![]), &local());
            assert!(!is_offered(&context, &local().saved.id));
            assert!(is_offered(&context, &cache_local().saved.id));
            assert!(plan_of(plan(&context, &Answers::new())).after.is_empty());
        }

        #[test]
        fn shows_not_subscribed_and_the_empty_state_with_no_subscription_and_sends_neither_subscribe_nor_psubscribe() {
            let page = page_of();
            assert_eq!(shown(&page).state, "■ Not subscribed");
            assert_eq!(
                messages(&MessagesInput { page: &page, now: NOW, read_only: None, range: None }).empty.as_deref(),
                Some(
                    "Subscribe to a channel or to a pattern to see its messages. A message published before you subscribe is not shown: Redis does not keep it."
                )
            );
            let context = pubsub_context("pubsub.show", pubsub_state(vec![page]), &cache_local());
            assert!(plan_of(plan(&context, &Answers::new())).steps.is_empty());
        }

        #[test]
        fn shows_the_state_on_one_line_listening_paused_with_the_messages_held_disconnected_with_the_next_try() {
            let listening = page_with(PageConnection::Open, vec![orders()]);
            assert_eq!(shown(&listening).state, "● Listening");
            let paused = paused_page(&listening);
            assert_eq!(shown(&paused).state, "❚❚ Paused");
            let mut held = paused.clone();
            held.kept = messages_after(&paused.kept, &vec![arrived("orders", "x"); 42]);
            assert_eq!(shown(&held).state, "❚❚ Paused · 42 new");
            let pause = shown(&held).toolbar.pause;
            assert_eq!((pause.entry.label.as_str(), pause.entry.args), ("Resume (42)", Some(json!("resume"))));
            let mut disconnected = page_with(PageConnection::Disconnected, vec![orders()]);
            disconnected.fields.retry_at = Some(NOW + 3500.0);
            assert_eq!(shown(&disconnected).state, "■ Disconnected · trying again in 4 s");
            let not_connected = page_with(PageConnection::NotConnected, vec![]);
            assert_eq!(
                shown(&not_connected).connect.and_then(|connect| connect.entry.feature).as_deref(),
                Some("connection.connect")
            );
        }

        #[test]
        fn counts_the_subscriptions_and_the_messages_and_keeps_the_messages_that_arrive_while_another_tab_is_active() {
            let mut page = page_with(PageConnection::Open, vec![orders(), news()]);
            page.kept = kept_with(&[arrived("orders", "x")]);
            assert_eq!(shown(&page).counts, "2 subscriptions · 1 message");
        }

        #[test]
        fn restores_a_page_with_no_messages_not_paused() {
            let mut restored = page_of();
            restored.fields.subscriptions = vec![orders()];
            assert_eq!(
                (restored.kept.listed.len(), restored.kept.paused, restored.fields.page_connection),
                (0, false, PageConnection::Closed)
            );
        }

        #[test]
        fn disables_publish_on_cache_production_with_the_connection_cache_production_is_read_only_and_offers_subscribe()
        {
            let page = page_on(&cache_production());
            let shown =
                view(&ShowInput { connection_name: "Cache production".into(), read_only: true, ..input(&page) });
            assert_eq!(
                shown.toolbar.publish.entry.disabled.as_deref(),
                Some("The connection Cache production is read-only.")
            );
            assert_eq!(shown.toolbar.name.subscribe.entry.disabled, None);
            assert_eq!(shown.read_only.as_deref(), Some("Read-only"));
        }

        #[test]
        fn shows_events_of_only_with_a_linked_mongodb_connection_set_to_off_by_default() {
            let page = page_of();
            assert!(shown(&page).toolbar.events_of.is_none());
            let linked = vec![LinkedConnection { id: local().saved.id, name: "Local".into() }];
            let choices = view(&ShowInput { linked, ..input(&page) }).toolbar.events_of.unwrap().choices;
            assert_eq!(
                choices.iter().map(|each| (each.label.as_str(), each.chosen)).collect::<Vec<_>>(),
                vec![("Off", true), ("Local", false)]
            );
        }

        #[test]
        fn hides_the_inspector_island_with_no_row_selected() {
            assert!(!shown(&page_of()).inspector);
        }

        #[test]
        fn keeps_the_subscriptions_the_kind_the_filter_events_of_and_the_last_channel_with_the_tab_not_the_messages() {
            let kept = page_choices(&subscribed_page());
            let subscriptions: Json = serde_json::from_str(kept["subscriptions"].as_str().unwrap()).unwrap();
            assert_eq!(
                subscriptions,
                json!([
                    subscription_args(&NamedSubscription { kind: SubscriptionKind::Channel, name: bytes("orders") }),
                    subscription_args(&NamedSubscription { kind: SubscriptionKind::Pattern, name: bytes("news:*") }),
                ])
            );
            assert_eq!(
                [&kept["nameKind"], &kept["filter"], &kept["eventsOf"], &kept["lastChannel"]],
                [&json!("pattern"), &json!("paid"), &json!("c-local"), &json!("orders")]
            );
            assert!(!Json::Object(kept).to_string().contains("\"a\""));
        }

        #[test]
        fn restores_the_same_subscriptions_not_answered_yet_with_no_message_and_not_paused() {
            let restored =
                restored_page(cache_local().saved.id, &page_choices(&subscribed_page()), OFFSET, Some(&app_link()));
            assert_eq!(
                restored
                    .fields
                    .subscriptions
                    .iter()
                    .map(|each| (each.kind, each.name.as_text().unwrap().to_owned()))
                    .collect::<Vec<_>>(),
                vec![
                    (SubscriptionKind::Channel, "orders".to_owned()),
                    (SubscriptionKind::Pattern, "news:*".to_owned())
                ]
            );
            assert!(restored.fields.subscriptions.iter().all(|each| !each.answered && each.received == 0));
            assert!(restored.kept.listed.is_empty());
            assert!(!restored.kept.paused);
            assert_eq!(restored.kept.link, Some(app_link()));
            assert_eq!(restored.fields.filter.text, "paid");
            assert_eq!(
                restored.fields.filter.subscription.as_ref().map(|each| each.kind),
                Some(SubscriptionKind::Channel)
            );
            assert_eq!(
                (restored.fields.name_kind, restored.fields.events_of.clone(), restored.fields.last_channel.as_deref()),
                (NameKind::Pattern, Some(local().saved.id), Some("orders"))
            );
        }

        #[test]
        fn restores_no_events_of_when_the_mongodb_connection_is_no_longer_linked_and_nothing_from_a_broken_memory() {
            assert_eq!(
                restored_page(cache_local().saved.id, &page_choices(&subscribed_page()), OFFSET, None).fields.events_of,
                None
            );
            let broken = json!({ "subscriptions": "[not json" }).as_object().cloned().unwrap();
            assert!(restored_page(cache_local().saved.id, &broken, OFFSET, None).fields.subscriptions.is_empty());
        }

        #[test]
        fn keeps_the_kind_and_the_filter_the_page_asks_to_keep_with_one_app_step_and_reads_them_back() {
            let state = pubsub_state(vec![subscribed_page()]);
            let choices = json!({ "nameKind": "channel", "filter": "refund", "filterSubscription": { "kind": "pattern", "hex": "6e2a" } });
            let outcome = || {
                plan(
                    &pubsub_context("pubsub.show", state.clone(), &cache_local()),
                    &first_answers(json!({ "choices": choices })),
                )
            };
            assert_eq!(
                step_texts(outcome()),
                vec!["keep the kind and the filter of the Pub/Sub page of Cache local with its tab"]
            );
            let step = to_json(&plan_of(outcome()).steps[0]);
            assert_eq!((&step["kind"], &step["action"]), (&json!("app"), &json!("pubsub.choices")));
            assert_eq!(
                choices_asked(choices.as_object().unwrap()),
                Some(ChoicesAsked {
                    name_kind: NameKind::Channel,
                    filter: MessageFilter {
                        text: "refund".into(),
                        subscription: Some(NamedSubscription { kind: SubscriptionKind::Pattern, name: bytes("n*") }),
                    },
                })
            );
            assert_eq!(choices_asked(&JsonObject::new()), None);
        }
    }
}
