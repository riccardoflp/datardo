//! Ported from `src/features/saved-query/show.ts`
//! Feature: saved-query.show
//!
//! The queries list: the saved and the recent queries of the collection, under the **Queries** button of the query bar
//! and of the pipeline editor, to run one again, save, rename, move or delete one. It is drawn from what
//! `saved-query.list` read; the main process reads it again while the list is open when the queries folder changes.

use super::list::CollectionQueries;
use super::text;
use super::types::{QueryText, RecentQuery, SavedQuery, pin_of_saved, query_json, saved_ref};
use crate::aggregate::to_text::{pipeline_summary, pipeline_text};
use datardo_shared::js::{is_js_space, js_trim, math_round};
use datardo_shared::json::{Json, JsonObject, to_json};
use datardo_shared::zone::LocalZone;
use serde::Serialize;

/// A button that opens the list: its text and its element identifier.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
pub struct QueriesButton {
    /// Its text.
    pub label: &'static str,
    /// Its element identifier.
    pub element: &'static str,
}

/// **Queries**, in the query bar and in the toolbar of the pipeline editor, which opens the list.
pub const QUERIES_BUTTON: QueriesButton =
    QueriesButton { label: text::commands::SHOW, element: "saved-query.show@query-bar" };

/// The collection the list is of: its connection, database and collection, as the controls send them.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct ShowWhere {
    /// The connection.
    pub connection: String,
    /// The database.
    pub database: String,
    /// The collection.
    pub collection: String,
}

/// What the list is drawn from.
#[derive(Clone, PartialEq, Debug)]
pub struct ShowState<'a> {
    /// The collection.
    pub place: &'a ShowWhere,
    /// What `saved-query.list` read; absent while it is read.
    pub queries: Option<&'a CollectionQueries>,
    /// The text of the search field.
    pub search: &'a str,
    /// The time, in milliseconds since 1970, for *5m ago*.
    pub now: f64,
    /// The local time zone, for the date of a query older than a week.
    pub zone: &'a LocalZone,
}

/// A control of the list: its text, the feature it starts, and what it is started with.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct ControlView {
    /// Its text.
    pub label: String,
    /// What explains it, on hover.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
    /// Its element identifier, written whole; absent for an entry whose card does not list this place yet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub element: Option<String>,
    /// The feature it starts.
    pub feature: String,
    /// What it is started with.
    pub args: Json,
}

/// The tag of a saved query: **Me** or **Folder**, with what explains it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct TagView {
    /// Its text.
    pub label: String,
    /// The lines of its explanation.
    pub tooltip: Vec<String>,
}

/// A saved query of the list.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct SavedItemView {
    /// Its name.
    pub name: String,
    /// Its description.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The query on one line.
    pub line: String,
    /// Its whole text, on hover.
    pub hover: String,
    /// Its tag.
    pub tag: TagView,
    /// When it was saved, for a query for me.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time: Option<String>,
    /// What runs it.
    pub run: ControlView,
    /// The entries of its **…** menu, in order.
    pub menu: Vec<ControlView>,
    /// What deletes it.
    pub delete: ControlView,
}

/// A recent query of the list.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct RecentItemView {
    /// The query on one line.
    pub line: String,
    /// Its whole text, on hover.
    pub hover: String,
    /// When it last ran.
    pub time: String,
    /// What runs it.
    pub run: ControlView,
    /// What saves it.
    pub save: ControlView,
    /// What forgets it.
    pub remove: ControlView,
}

/// The search field.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct SearchView {
    /// Its label.
    pub label: String,
    /// Its text.
    pub value: String,
}

/// A labelled control with its element identifier.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct LabelledView {
    /// Its text.
    pub label: String,
    /// Its element identifier.
    pub element: String,
}

/// **Saved** and its items.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct SavedSection {
    /// Its title.
    pub title: String,
    /// Its items.
    pub items: Vec<SavedItemView>,
}

/// **Recent**, **Clear** and its items.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct RecentSection {
    /// Its title.
    pub title: String,
    /// **Clear**.
    pub clear: LabelledView,
    /// Its items.
    pub items: Vec<RecentItemView>,
}

/// The list as it is drawn.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueriesListView {
    /// The search field.
    pub search: SearchView,
    /// **Save current**.
    pub save_current: LabelledView,
    /// Whether the queries are being read.
    pub loading: bool,
    /// *Queries you run on this collection appear here.* or *No queries match your search.*
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// **Saved**, absent when there is no saved query to show.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saved: Option<SavedSection>,
    /// **Recent** with **Clear**, absent when there is no recent query to show.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recent: Option<RecentSection>,
}

/// `source.replace(/\s+/gu, ' ').trim()`.
fn one_line(source: &str) -> String {
    let mut line = String::new();
    let mut in_space = false;
    for character in source.chars() {
        if is_js_space(character) {
            if !in_space {
                line.push(' ');
            }
            in_space = true;
        } else {
            line.push(character);
            in_space = false;
        }
    }
    js_trim(&line).to_owned()
}

/// The query on one line: for a find, the filter with its line breaks and runs of spaces as one space (`{}` when it
/// is empty), then ` sort ` and the sort, ` project ` and the projection when they are not empty; for a pipeline,
/// `aggregate` and the names of its enabled stages joined by ` → `.
#[must_use]
pub fn query_line(query: &QueryText) -> String {
    match query {
        QueryText::Pipeline(pipeline) => {
            if pipeline.stages.iter().any(|stage| stage.enabled) {
                format!("{} {}", text::show::AGGREGATE, pipeline_summary(&pipeline.stages))
            } else {
                text::show::EMPTY_PIPELINE.to_owned()
            }
        }
        QueryText::Find(find) => {
            let filter = one_line(&find.filter);
            let sort = one_line(&find.sort);
            let projection = one_line(&find.projection);
            let mut line = if filter.is_empty() { "{}".to_owned() } else { filter };
            if !sort.is_empty() {
                line.push_str(&format!(" {} {sort}", text::show::SORT));
            }
            if !projection.is_empty() {
                line.push_str(&format!(" {} {projection}", text::show::PROJECT));
            }
            line
        }
    }
}

/// The whole text of a query, shown on hover.
#[must_use]
pub fn query_hover(query: &QueryText) -> String {
    match query {
        QueryText::Pipeline(pipeline) => pipeline_text(&pipeline.stages),
        QueryText::Find(find) => [("filter", &find.filter), ("sort", &find.sort), ("project", &find.projection)]
            .into_iter()
            .filter(|(_, text)| !js_trim(text).is_empty())
            .map(|(label, text)| format!("{label}: {text}"))
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

/// *just now* under 60 seconds, then *5m ago*, *3h ago*, *2d ago*, and after 7 days the local date, `2024-03-01`.
#[must_use]
pub fn time_text(at: f64, now: f64, zone: &LocalZone) -> String {
    let seconds = math_round((now - at) / 1000.0);
    if seconds < 60.0 {
        return text::show::JUST_NOW.to_owned();
    }
    let minutes = math_round(seconds / 60.0);
    if minutes < 60.0 {
        return text::show::minutes_ago(minutes);
    }
    let hours = math_round(minutes / 60.0);
    if hours < 24.0 {
        return text::show::hours_ago(hours);
    }
    let days = math_round(hours / 24.0);
    if days < 7.0 {
        return text::show::days_ago(days);
    }
    // `new Date(NaN)` writes `NaN-NaN-NaN`.
    zone.fields(at).map_or_else(
        || "NaN-NaN-NaN".to_owned(),
        |date| format!("{}-{:02}-{:02}", date.year, date.month + 1, date.date),
    )
}

fn query_texts(query: &QueryText) -> Vec<&str> {
    match query {
        QueryText::Find(find) => vec![&find.filter, &find.sort, &find.projection],
        QueryText::Pipeline(pipeline) => {
            pipeline.stages.iter().flat_map(|stage| [stage.name.as_str(), stage.body.as_str()]).collect()
        }
    }
}

/// Whether an item holds the text searched in its name, description, filter, sort, projection or pipeline.
#[must_use]
pub fn matches_search(query: &QueryText, name: Option<&str>, description: Option<&str>, search: &str) -> bool {
    let wanted = js_trim(search).to_lowercase();
    let mut texts = vec![name.unwrap_or(""), description.unwrap_or("")];
    texts.extend(query_texts(query));
    wanted.is_empty() || texts.iter().any(|each| each.to_lowercase().contains(&wanted))
}

fn tag_of(query: &SavedQuery) -> TagView {
    match query {
        SavedQuery::Me(_) => {
            TagView { label: text::show::ME.to_owned(), tooltip: vec![text::show::ME_TOOLTIP.to_owned()] }
        }
        SavedQuery::Folder(query) => {
            let mut tooltip = vec![text::show::folder_tooltip(&query.file)];
            if let Some(connection) = &query.connection {
                tooltip.push(text::show::only_on(connection));
            }
            TagView { label: text::show::FOLDER.to_owned(), tooltip }
        }
    }
}

fn control(label: &str, element: &str, feature: &str, args: &JsonObject) -> ControlView {
    ControlView {
        label: label.to_owned(),
        tooltip: None,
        element: Some(element.to_owned()),
        feature: feature.to_owned(),
        args: Json::Object(args.clone()),
    }
}

fn menu_of(query: &SavedQuery, args: &JsonObject) -> Vec<ControlView> {
    let rename = control(text::show::RENAME, "saved-query.rename@item-menu", "saved-query.rename", args);
    let remove = control(text::show::DELETE, "saved-query.delete@item-menu", "saved-query.delete", args);
    let mut pin_args = JsonObject::new();
    pin_args.insert("action".to_owned(), Json::from("pin"));
    pin_args.insert("connection".to_owned(), args.get("connection").cloned().unwrap_or(Json::Null));
    pin_args.insert("pin".to_owned(), to_json(&pin_of_saved(query)));
    let pin = ControlView {
        label: text::show::PIN.to_owned(),
        tooltip: None,
        element: None,
        feature: "nav.pin".to_owned(),
        args: Json::Object(pin_args),
    };
    match query {
        SavedQuery::Me(_) => {
            let move_ = ControlView {
                tooltip: Some(text::move_::TO_FOLDER_DESCRIPTION.to_owned()),
                ..control(text::show::MOVE_TO_FOLDER, "saved-query.move@item-menu", "saved-query.move", args)
            };
            vec![rename, move_, pin, remove]
        }
        SavedQuery::Folder(_) => {
            let move_ = ControlView {
                tooltip: Some(text::move_::TO_MINE_DESCRIPTION.to_owned()),
                ..control(text::show::MOVE_TO_MINE, "saved-query.move@item-menu", "saved-query.move", args)
            };
            let reveal =
                control(text::show::REVEAL_FILE, "saved-query.reveal-file@item-menu", "saved-query.reveal-file", args);
            vec![rename, move_, reveal, pin, remove]
        }
    }
}

fn where_args(place: &ShowWhere) -> JsonObject {
    let mut args = JsonObject::new();
    args.insert("connection".to_owned(), Json::from(place.connection.as_str()));
    args.insert("database".to_owned(), Json::from(place.database.as_str()));
    args.insert("collection".to_owned(), Json::from(place.collection.as_str()));
    args
}

fn saved_item(state: &ShowState<'_>, query: &SavedQuery) -> SavedItemView {
    let mut args = where_args(state.place);
    args.insert("saved".to_owned(), saved_ref(query));
    let mut run = where_args(state.place);
    run.insert("query".to_owned(), query_json(query.query()));
    run.insert("name".to_owned(), Json::from(query.name()));
    SavedItemView {
        name: query.name().to_owned(),
        description: query.description().map(str::to_owned),
        line: query_line(query.query()),
        hover: query_hover(query.query()),
        tag: tag_of(query),
        time: match query {
            SavedQuery::Me(mine) => Some(time_text(mine.at, state.now, state.zone)),
            SavedQuery::Folder(_) => None,
        },
        run: control(query.name(), "saved-query.run@list", "saved-query.run", &run),
        menu: menu_of(query, &args),
        delete: control(text::show::DELETE_SAVED, "saved-query.delete@list", "saved-query.delete", &args),
    }
}

fn recent_item(state: &ShowState<'_>, recent: &RecentQuery) -> RecentItemView {
    let mut args = where_args(state.place);
    args.insert("query".to_owned(), query_json(&recent.query));
    let line = query_line(&recent.query);
    RecentItemView {
        hover: query_hover(&recent.query),
        time: time_text(recent.at, state.now, state.zone),
        run: control(&line, "saved-query.run@list", "saved-query.run", &args),
        save: control(text::show::SAVE_WITH_NAME, "saved-query.save@list", "saved-query.save", &args),
        remove: control(
            text::show::REMOVE_FROM_HISTORY,
            "saved-query.remove-recent@list",
            "saved-query.remove-recent",
            &args,
        ),
        line,
    }
}

fn message_of(queries: &CollectionQueries, shown: usize) -> Option<String> {
    if queries.saved.is_empty() && queries.recent.is_empty() {
        return Some(text::show::EMPTY.to_owned());
    }
    (shown == 0).then(|| text::show::NO_MATCH.to_owned())
}

/// Feature: saved-query.show — the queries list, from the queries of the collection and the text searched.
#[must_use]
pub fn view(state: &ShowState<'_>) -> QueriesListView {
    let search = SearchView { label: text::show::SEARCH.to_owned(), value: state.search.to_owned() };
    let save_current =
        LabelledView { label: text::show::SAVE_CURRENT.to_owned(), element: "saved-query.save@list".to_owned() };
    let Some(queries) = state.queries else {
        return QueriesListView { search, save_current, loading: true, message: None, saved: None, recent: None };
    };
    let saved: Vec<SavedItemView> = queries
        .saved
        .iter()
        .filter(|each| matches_search(each.query(), Some(each.name()), each.description(), state.search))
        .map(|each| saved_item(state, each))
        .collect();
    let recent: Vec<RecentItemView> = queries
        .recent
        .iter()
        .filter(|each| matches_search(&each.query, None, None, state.search))
        .map(|each| recent_item(state, each))
        .collect();
    QueriesListView {
        search,
        save_current,
        loading: false,
        message: message_of(queries, saved.len() + recent.len()),
        saved: (!saved.is_empty()).then(|| SavedSection { title: text::show::SAVED.to_owned(), items: saved }),
        recent: (!recent.is_empty()).then(|| RecentSection {
            title: text::show::RECENT.to_owned(),
            clear: LabelledView {
                label: text::show::CLEAR.to_owned(),
                element: "saved-query.clear-recent@list".to_owned(),
            },
            items: recent,
        }),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod saved_query_show {
        use super::super::*;
        use crate::connection::testing::{assert_json, assert_match};
        use crate::saved_query::testing::{find, in_folder, list_of, mine, now, paid, pipeline};
        use crate::saved_query::types::{FolderSavedQuery, MySavedQuery};
        use serde_json::json;

        fn shown(queries: Option<&CollectionQueries>, search: &str) -> QueriesListView {
            let place = ShowWhere {
                connection: "c-local".to_owned(),
                database: "shop".to_owned(),
                collection: "orders".to_owned(),
            };
            view(&ShowState { place: &place, queries, search, now: now(), zone: &LocalZone::UTC })
        }

        fn saved_names(list: &QueriesListView) -> Vec<String> {
            list.saved
                .as_ref()
                .map(|saved| saved.items.iter().map(|each| each.name.clone()).collect())
                .unwrap_or_default()
        }

        #[test]
        fn shows_queries_you_run_on_this_collection_appear_here_on_a_collection_where_nothing_was_run_or_saved() {
            let list = shown(Some(&list_of(vec![], vec![])), "");
            assert_eq!(list.message.as_deref(), Some("Queries you run on this collection appear here."));
            assert!(list.saved.is_none());
            assert!(list.recent.is_none());
            assert_eq!(list.search.label, "Search queries");
            assert_json(&list.save_current, &json!({ "label": "Save current", "element": "saved-query.save@list" }));
        }

        #[test]
        fn keeps_the_items_whose_name_description_filter_sort_projection_or_pipeline_text_holds_the_search_ignoring_case()
         {
            let queries = list_of(
                vec![
                    SavedQuery::Me(mine("Paid", paid())),
                    SavedQuery::Me(MySavedQuery {
                        description: Some("Over ONE hundred".to_owned()),
                        ..mine("Big", find("{}", "", ""))
                    }),
                    SavedQuery::Folder(in_folder(
                        "Stages",
                        "s.json",
                        pipeline(&[("$group", "{ _id: \"$city\" }", true)]),
                    )),
                ],
                vec![RecentQuery { query: find("{ a: 1 }", "{ createdAt: -1 }", ""), at: now() }],
            );
            assert_eq!(saved_names(&shown(Some(&queries), "one")), ["Big"]);
            assert_eq!(saved_names(&shown(Some(&queries), "CITY")), ["Stages"]);
            assert_eq!(shown(Some(&queries), "createdat").recent.map(|recent| recent.items.len()), Some(1));
            assert!(shown(Some(&queries), "createdat").saved.is_none());
            assert_eq!(
                shown(Some(&queries), "nothing like it").message.as_deref(),
                Some("No queries match your search.")
            );
        }

        #[test]
        fn writes_a_find_on_one_line_with_its_sort_and_its_projection() {
            assert_eq!(
                query_line(&find("{ status: \"paid\" }", "{ createdAt: -1 }", "")),
                "{ status: \"paid\" } sort { createdAt: -1 }"
            );
            assert_eq!(query_line(&find("", "", "{ total: 1 }")), "{} project { total: 1 }");
            assert_eq!(query_line(&find("{\n  a:   1\n}", "", "")), "{ a: 1 }");
        }

        #[test]
        fn writes_a_pipeline_of_match_a_disabled_sort_and_group_as_aggregate_match_group() {
            assert_eq!(
                query_line(&pipeline(&[
                    ("$match", "{}", true),
                    ("$sort", "{ a: 1 }", false),
                    ("$group", "{ _id: 1 }", true)
                ])),
                "aggregate $match → $group"
            );
            assert_eq!(query_line(&pipeline(&[("$match", "{}", false)])), "aggregate empty pipeline");
        }

        #[test]
        fn shows_just_now_5m_ago_3h_ago_2d_ago_then_the_date() {
            let zone = LocalZone::UTC;
            assert_eq!(time_text(now() - 30_000.0, now(), &zone), "just now");
            assert_eq!(time_text(now() - 5.0 * 60_000.0, now(), &zone), "5m ago");
            assert_eq!(time_text(now() - 3.0 * 3_600_000.0, now(), &zone), "3h ago");
            assert_eq!(time_text(now() - 2.0 * 86_400_000.0, now(), &zone), "2d ago");
            let date = time_text(now() - 30.0 * 86_400_000.0, now(), &zone);
            assert!(date == "2026-10-18" || date == "2026-10-19", "{date}");
        }

        #[test]
        fn tags_a_query_in_the_folder_folder_with_no_time_and_one_for_me_me_with_its_time() {
            let shared = FolderSavedQuery {
                connection: Some("Production".to_owned()),
                ..in_folder("Shared", "shared.json", find("{}", "", ""))
            };
            let list = shown(
                Some(&list_of(vec![SavedQuery::Me(mine("Paid", paid())), SavedQuery::Folder(shared)], vec![])),
                "",
            );
            let items = list.saved.map(|saved| saved.items).unwrap_or_default();
            assert_match(
                &items[0],
                &json!({ "name": "Paid", "tag": { "label": "Me", "tooltip": ["Saved for you, in Datardo"] }, "time": "1m ago" }),
            );
            assert_match(
                &items[1],
                &json!({
                    "name": "Shared",
                    "tag": {
                        "label": "Folder",
                        "tooltip": ["In the folder: shop/orders/shared.json", "Only on the connection Production"],
                    },
                }),
            );
            assert_eq!(items[1].time, None);
        }

        #[test]
        fn runs_the_query_of_an_item_saved_query_run_with_the_item_as_it_is_listed() {
            let list = shown(
                Some(&list_of(
                    vec![SavedQuery::Me(mine("Paid", paid()))],
                    vec![RecentQuery { query: find("{ a: 1 }", "", ""), at: now() }],
                )),
                "",
            );
            assert_match(
                &list.saved.as_ref().unwrap().items[0].run,
                &json!({
                    "element": "saved-query.run@list",
                    "feature": "saved-query.run",
                    "args": {
                        "connection": "c-local",
                        "database": "shop",
                        "collection": "orders",
                        "name": "Paid",
                        "query": { "filter": "{ status: \"paid\" }" },
                    },
                }),
            );
            assert_match(
                &list.recent.as_ref().unwrap().items[0].run,
                &json!({ "element": "saved-query.run@list", "args": { "query": { "filter": "{ a: 1 }" } } }),
            );
        }

        #[test]
        fn gives_the_menu_rename_move_to_the_folder_pin_and_delete_for_me_and_move_to_my_queries_and_reveal_file_in_the_folder()
         {
            let list = shown(
                Some(&list_of(
                    vec![SavedQuery::Me(mine("A", paid())), SavedQuery::Folder(in_folder("B", "b.json", paid()))],
                    vec![],
                )),
                "",
            );
            let items = list.saved.map(|saved| saved.items).unwrap_or_default();
            let labels = |item: &SavedItemView| item.menu.iter().map(|each| each.label.clone()).collect::<Vec<_>>();
            assert_eq!(labels(&items[0]), ["Rename…", "Move to the folder", "Pin", "Delete"]);
            assert_eq!(labels(&items[1]), ["Rename…", "Move to my queries", "Reveal file", "Pin", "Delete"]);
            assert_eq!(
                items[0].menu[1].tooltip.as_deref(),
                Some("Save it as a file in the folder, shared through git")
            );
            assert_eq!(
                items[1].menu[1].tooltip.as_deref(),
                Some("Keep it only for you and delete its file from the folder")
            );
        }

        #[test]
        fn shows_saved_only_with_saved_queries_and_recent_only_with_recent_ones() {
            let only_recent =
                shown(Some(&list_of(vec![], vec![RecentQuery { query: find("{ a: 1 }", "", ""), at: now() }])), "");
            assert!(only_recent.saved.is_none());
            assert_match(
                &only_recent.recent,
                &json!({ "title": "Recent", "clear": { "label": "Clear", "element": "saved-query.clear-recent@list" } }),
            );
            assert_match(
                &only_recent.recent.as_ref().unwrap().items[0],
                &json!({
                    "save": { "label": "Save with a name", "element": "saved-query.save@list" },
                    "remove": { "label": "Remove from history", "element": "saved-query.remove-recent@list" },
                }),
            );
            assert!(shown(Some(&list_of(vec![SavedQuery::Me(mine("Paid", paid()))], vec![])), "").recent.is_none());
        }

        #[test]
        fn shows_the_list_loading_until_the_queries_are_read() {
            assert!(shown(None, "").loading);
        }

        // From `test/unit/saved-query/wiring.test.ts`.

        #[test]
        fn offers_queries_save_query_and_clear_recent_queries_in_go_to_on_a_collection_tab_only() {
            use crate::connection::testing::from_json;
            use crate::palette::run_command::is_offered;
            use crate::saved_query::testing::app_state;
            use datardo_shared::state::tabs::Tab;
            let tab: Tab = from_json(json!({
                "id": "t1",
                "shows": { "kind": "collection", "connection": "c-local", "database": "shop", "collection": "orders" },
                "lastActive": 0,
                "loaded": true,
            }));
            let mut base = app_state();
            base.connections.live = from_json(json!({ "c-local": { "state": "connected" } }));
            base.nav.current = Some("c-local".into());
            let mut with_tab = base.clone();
            with_tab.tabs.active = Some(tab.id.clone());
            with_tab.tabs.tabs = vec![tab];
            for id in ["saved-query.show", "saved-query.save", "saved-query.save:folder", "saved-query.clear-recent"] {
                assert!(is_offered(&with_tab, id), "{id}");
                assert!(!is_offered(&base, id), "{id}");
            }
            assert!(is_offered(&base, "saved-query.choose-folder"));
        }
    }
}
