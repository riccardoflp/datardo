//! The pure rules of the tabs the core needs to open, close and restore them, until `datardo_features` has the tab
//! features of their round: the key of what a tab shows (`tab.same-target`), its path (`nav.path`), its name in a step
//! (`tab.types`), the places of **Back** (`nav.back`), what `session.json` keeps (`tab.restore`) and the tabs a removed
//! connection closes (`tab.connection-gone`). Each is ported as it is from `src/features`, and goes once the feature
//! crate has it.

use datardo_features::nav::text::page_title;
use datardo_features::tab::text as tab_text;
use datardo_shared::feature::Platform;
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use datardo_shared::state::AppState;
use datardo_shared::state::nav::{NavHistory, NavPlace};
use datardo_shared::state::tabs::{Tab, TabSeed, TabShows, TabsState, connection_of_shows};

/// Whether paths are compared without regard to case: on Windows and macOS.
fn is_case_folded(platform: Platform) -> bool {
    matches!(platform, Platform::Windows | Platform::Macos)
}

/// A number written as text, as one value whatever its type: `7`, `7.0` and `7e0` are `7` (`numberValue`).
#[must_use]
pub fn number_value(written: &str) -> String {
    let trimmed = written.trim();
    let (sign, rest) = match trimmed.strip_prefix(['+', '-']) {
        Some(rest) => (&trimmed[..1], rest),
        None => ("", trimmed),
    };
    let (whole, fraction) = rest.split_once('.').unwrap_or((rest, ""));
    let plain = whole.chars().all(|c| c.is_ascii_digit()) && fraction.chars().all(|c| c.is_ascii_digit());
    if !plain {
        return match trimmed.parse::<f64>() {
            Ok(value) if value.is_finite() => datardo_shared::text_units::js_number_text(value),
            Ok(value) if value.is_nan() => "NaN".to_owned(),
            Ok(value) => (if value > 0.0 { "Infinity" } else { "-Infinity" }).to_owned(),
            Err(_) => "NaN".to_owned(),
        };
    }
    let whole = whole.trim_start_matches('0');
    let whole = if whole.is_empty() { "0" } else { whole };
    let fraction = fraction.trim_end_matches('0');
    let digits = if fraction.is_empty() { whole.to_owned() } else { format!("{whole}.{fraction}") };
    if digits == "0" || sign != "-" { digits } else { format!("-{digits}") }
}

const NUMBER_WRAPPERS: [&str; 4] = ["$numberInt", "$numberLong", "$numberDouble", "$numberDecimal"];

/// The JSON text of a value as `JSON.stringify` writes it.
fn stringify(value: &Json) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

fn id_value(json: &Json) -> String {
    if let Some(number) = json.as_f64() {
        return format!("number:{}", number_value(&datardo_shared::text_units::js_number_text(number)));
    }
    if let Some(object) = json.as_object()
        && let (1, Some((name, Json::String(text)))) = (object.len(), object.iter().next())
        && NUMBER_WRAPPERS.contains(&name.as_str())
    {
        return format!("number:{}", number_value(text));
    }
    format!("value:{}", stringify(json))
}

fn id_key(id: &str, id_json: Option<&String>, new_document: Option<u64>) -> String {
    if let Some(number) = new_document {
        return format!("new:{number}");
    }
    match id_json {
        None => format!("text:{id}"),
        Some(written) => {
            serde_json::from_str::<Json>(written).map_or_else(|_| format!("text:{written}"), |json| id_value(&json))
        }
    }
}

/// The hexadecimal of the bytes of a text (`hexOfText`).
fn hex_of_text(name: &str) -> String {
    name.bytes().map(|byte| format!("{byte:02x}")).collect()
}

fn listed(values: Vec<Json>) -> String {
    stringify(&Json::Array(values))
}

/// The key of what a tab shows (`tab.same-target`): `page:settings` for a tab of the app; the kind and what tells the
/// others apart.
#[must_use]
pub fn target_key(target: &TabShows, platform: Platform) -> String {
    match target {
        TabShows::App { page, edits, engine, .. } => match (edits, engine) {
            (Some(edits), _) => format!("page:{page}:{edits}"),
            (None, Some(engine)) => format!(
                "page:{page}:new:{}",
                stringify(&serde_json::to_value(engine).unwrap_or_default()).trim_matches('"')
            ),
            (None, None) => format!("page:{page}"),
        },
        TabShows::Collection { connection, database, collection, .. } => format!(
            "collection:{}",
            listed(vec![connection.as_str().into(), database.as_str().into(), collection.as_str().into()])
        ),
        TabShows::Document { connection, database, collection, id, id_json, new_document, .. } => format!(
            "document:{}",
            listed(vec![
                connection.as_str().into(),
                database.as_str().into(),
                collection.as_str().into(),
                id_key(id, id_json.as_ref(), *new_document).into(),
            ])
        ),
        TabShows::Keys { connection, database, namespace, .. } => format!(
            "keys:{}",
            listed(vec![connection.as_str().into(), (*database).into(), namespace.clone().unwrap_or_default().into()])
        ),
        TabShows::Key { connection, database, key, key_hex, .. } => format!(
            "key:{}",
            listed(vec![
                connection.as_str().into(),
                (*database).into(),
                key_hex.clone().unwrap_or_else(|| hex_of_text(key)).into()
            ])
        ),
        TabShows::Playground { connection, title, file } => match file {
            None => format!("playground:unsaved:{}", listed(vec![connection.as_str().into(), title.as_str().into()])),
            Some(file) => {
                let path = if platform == Platform::Windows { file.replace('/', "\\") } else { file.clone() };
                format!("playground:{}", if is_case_folded(platform) { path.to_lowercase() } else { path })
            }
        },
        TabShows::Console { connection } => format!("console:{}", listed(vec![connection.as_str().into()])),
        TabShows::Page { connection, page, database, of, .. } => {
            let mut values: Vec<Json> =
                vec![connection.as_str().into(), page.as_str().into(), database.clone().map_or(Json::Null, Json::from)];
            values.extend(of.iter().flatten().map(|side| Json::from(side.as_str())));
            format!("connection-page:{}", listed(values))
        }
    }
}

/// The name of a saved connection, or its id when it is not saved.
#[must_use]
pub fn connection_name(state: &AppState, connection: &ConnectionId) -> String {
    state
        .connections
        .saved
        .iter()
        .find(|saved| saved.saved.id == *connection)
        .map_or_else(|| connection.to_string(), |saved| saved.saved.name.clone())
}

/// Whether a connection is saved.
#[must_use]
pub fn is_saved(state: &AppState, connection: &ConnectionId) -> bool {
    state.connections.saved.iter().any(|saved| saved.saved.id == *connection)
}

/// The levels of a namespace, each with its separator: `orders:2026:` gives `orders:` and `2026:`.
fn namespace_levels(namespace: &str, separator: &str) -> Vec<String> {
    if separator.is_empty() {
        return vec![namespace.to_owned()];
    }
    let parts: Vec<&str> = namespace.split(separator).collect();
    parts[..parts.len().saturating_sub(1)].iter().map(|part| format!("{part}{separator}")).collect()
}

fn redis_levels(database: u32, namespace: &str, separator: &str) -> Vec<String> {
    let mut levels = vec![format!("db{database}")];
    if !namespace.is_empty() {
        levels.extend(namespace_levels(namespace, separator));
    }
    levels
}

/// The whole path of what a tab shows, as the scope bar writes it: `Local / shop / orders`, `Settings` (`pathOf`).
#[must_use]
pub fn path_of(state: &AppState, shows: &TabShows) -> String {
    let segments: Vec<String> = match shows {
        TabShows::App { page, .. } => vec![page_title(page)],
        TabShows::Collection { connection, database, collection, .. } => {
            vec![connection_name(state, connection), database.clone(), collection.clone()]
        }
        TabShows::Document { connection, database, collection, id, .. } => {
            vec![connection_name(state, connection), database.clone(), collection.clone(), id.clone()]
        }
        TabShows::Keys { connection, database, namespace, separator } => {
            let mut all = vec![connection_name(state, connection)];
            all.extend(redis_levels(*database, namespace.as_deref().unwrap_or_default(), separator));
            all
        }
        TabShows::Key { connection, database, key, separator, .. } => {
            let levels = namespace_levels(key, separator);
            let joined = levels.concat();
            let rest = key.get(joined.len()..).unwrap_or_default().to_owned();
            let mut all = vec![connection_name(state, connection)];
            all.extend(redis_levels(*database, &joined, separator));
            all.push(rest);
            all
        }
        TabShows::Page { connection, title, database, .. } => match database {
            None => vec![connection_name(state, connection), title.clone()],
            Some(database) => vec![connection_name(state, connection), database.clone(), title.clone()],
        },
        TabShows::Playground { connection, title, .. } => vec![connection_name(state, connection), title.clone()],
        TabShows::Console { connection } => {
            vec![connection_name(state, connection), tab_text::titles::CONSOLE.to_owned()]
        }
    };
    segments.join(" / ")
}

/// What a tab is named in the steps of a plan: `shop.orders of Local`, `Settings` (`stepName`).
#[must_use]
pub fn step_name(state: &AppState, shows: &TabShows) -> String {
    let name = match shows {
        TabShows::App { page, .. } => return page_title(page),
        TabShows::Collection { database, collection, .. } => format!("{database}.{collection}"),
        TabShows::Document { database, collection, id, .. } => format!("{database}.{collection} {id}"),
        TabShows::Keys { database, namespace, .. } => match namespace {
            None => format!("db{database}"),
            Some(namespace) => format!("{namespace} in db{database}"),
        },
        TabShows::Key { database, key, .. } => format!("{key} in db{database}"),
        TabShows::Page { title, database, .. } => match database {
            None => title.clone(),
            Some(database) => format!("{title} · {database}"),
        },
        TabShows::Playground { title, .. } => title.clone(),
        TabShows::Console { .. } => tab_text::titles::CONSOLE.to_owned(),
    };
    match connection_of_shows(shows) {
        Some(connection) => tab_text::steps::of(&name, &connection_name(state, connection)),
        None => name,
    }
}

/// **Playground** and the lowest number no playground never saved of the group has (`newPlaygroundTitle`).
#[must_use]
pub fn new_playground_title<'a>(siblings: impl IntoIterator<Item = &'a TabShows>) -> String {
    let taken: Vec<&str> = siblings
        .into_iter()
        .filter_map(|shows| match shows {
            TabShows::Playground { title, file: None, .. } => Some(title.as_str()),
            _ => None,
        })
        .collect();
    let mut number = 1.0;
    while taken.contains(&tab_text::titles::playground(number).as_str()) {
        number += 1.0;
    }
    tab_text::titles::playground(number)
}

/// The place of a tab, for **Back** and **Forward** (`placeOf`).
#[must_use]
pub fn place_of(state: &AppState, tab: &Tab) -> NavPlace {
    NavPlace {
        shows: target_key(&tab.shows, state.app.platform),
        path: path_of(state, &tab.shows),
        page: match &tab.shows {
            TabShows::App { page, .. } => Some(page.clone()),
            _ => None,
        },
        connection: connection_of_shows(&tab.shows).cloned(),
        section: tab.section.clone(),
    }
}

/// How many places **Back** keeps.
const HISTORY_LIMIT: usize = 100;

/// The places after one is visited: those ahead are dropped, the same place twice in a row is kept once, and the
/// oldest go first beyond 100 (`visit`).
#[must_use]
pub fn visit(history: &NavHistory, place: NavPlace) -> NavHistory {
    let shown = usize::try_from(history.index).ok().and_then(|index| history.places.get(index));
    if shown.is_some_and(|shown| shown.shows == place.shows && shown.section == place.section) {
        return history.clone();
    }
    let kept = usize::try_from(history.index + 1).unwrap_or(0).min(history.places.len());
    let mut places: Vec<NavPlace> = history.places[..kept].to_vec();
    places.push(place);
    if places.len() > HISTORY_LIMIT {
        places.drain(..places.len() - HISTORY_LIMIT);
    }
    let index = i64::try_from(places.len()).unwrap_or(1) - 1;
    NavHistory { places, index }
}

/// The places without those of connections no longer saved, the place shown kept where it was (`withoutUnreachable`).
#[must_use]
pub fn without_unreachable(history: &NavHistory, state: &AppState) -> NavHistory {
    let reachable = |place: &NavPlace| place.connection.as_ref().is_none_or(|connection| is_saved(state, connection));
    let places: Vec<NavPlace> = history.places.iter().filter(|place| reachable(place)).cloned().collect();
    let until = usize::try_from(history.index + 1).unwrap_or(0).min(history.places.len());
    let shown_before = history.places[..until].iter().filter(|place| reachable(place)).count();
    NavHistory { places, index: i64::try_from(shown_before).unwrap_or(1).saturating_sub(1).max(0) }
}

/// Whether a tab shows something of a connection: its own, or one side of a comparison (`isOfConnection`).
#[must_use]
pub fn is_of_connection(tab: &Tab, connection: &ConnectionId) -> bool {
    if connection_of_shows(&tab.shows) == Some(connection) {
        return true;
    }
    match &tab.shows {
        TabShows::Page { of: Some(of), .. } => of.iter().any(|side| side.starts_with(&format!("{connection}/"))),
        _ => false,
    }
}

/// What is saved of the tabs in `session.json`.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Session {
    /// The tabs in the order of the strip.
    pub tabs: Vec<TabSeed>,
    /// The index of the active tab in `tabs`.
    pub active: Option<i64>,
    /// The connections whose group is collapsed.
    pub collapsed: Vec<ConnectionId>,
}

fn seed_of(tab: &Tab) -> TabSeed {
    TabSeed {
        shows: tab.shows.clone(),
        section: tab.section.clone(),
        memory: tab.memory.clone(),
        draft: tab.draft.clone(),
    }
}

/// What is saved of the open tabs; with `datardo.tab.restore` off, only the tabs that have a draft (`sessionOf`).
#[must_use]
pub fn session_of(tabs: &TabsState, restore_on: bool) -> Session {
    let kept: Vec<&Tab> = tabs.tabs.iter().filter(|tab| restore_on || tab.draft.is_some()).collect();
    let active = kept.iter().position(|tab| Some(&tab.id) == tabs.active.as_ref());
    Session {
        tabs: kept.iter().map(|tab| seed_of(tab)).collect(),
        active: if restore_on { active.and_then(|index| i64::try_from(index).ok()) } else { None },
        collapsed: if restore_on {
            tabs.collapsed
                .iter()
                .filter(|connection| kept.iter().any(|tab| connection_of_shows(&tab.shows) == Some(*connection)))
                .cloned()
                .collect()
        } else {
            Vec::new()
        },
    }
}

/// What is restored of a saved session: never a tab whose connection is no longer saved (`restoredSession`).
#[must_use]
pub fn restored_session(
    session: &Session,
    restore_on: bool,
    is_saved: Option<&dyn Fn(&ConnectionId) -> bool>,
) -> Session {
    let is_kept = |seed: &TabSeed| {
        (restore_on || seed.draft.is_some())
            && connection_of_shows(&seed.shows).is_none_or(|connection| is_saved.is_none_or(|saved| saved(connection)))
    };
    let kept_indexes: Vec<usize> = (0..session.tabs.len()).filter(|index| is_kept(&session.tabs[*index])).collect();
    let tabs: Vec<TabSeed> = kept_indexes.iter().map(|index| session.tabs[*index].clone()).collect();
    let active = session
        .active
        .and_then(|active| usize::try_from(active).ok())
        .and_then(|active| kept_indexes.iter().position(|index| *index == active));
    Session {
        active: if restore_on { active.and_then(|index| i64::try_from(index).ok()) } else { None },
        collapsed: if restore_on {
            session
                .collapsed
                .iter()
                .filter(|connection| tabs.iter().any(|seed| connection_of_shows(&seed.shows) == Some(*connection)))
                .cloned()
                .collect()
        } else {
            Vec::new()
        },
        tabs,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use serde_json::json;

    fn shows(value: Json) -> TabShows {
        serde_json::from_value(value).unwrap()
    }

    mod the_target_key {
        use super::*;

        #[test]
        fn is_the_page_for_a_tab_of_the_app() {
            assert_eq!(
                target_key(&shows(json!({ "kind": "app", "page": "settings" })), Platform::Linux),
                "page:settings"
            );
            assert_eq!(
                target_key(
                    &shows(json!({ "kind": "app", "page": "connection-form", "engine": "redis" })),
                    Platform::Linux
                ),
                "page:connection-form:new:redis"
            );
            assert_eq!(
                target_key(
                    &shows(json!({ "kind": "app", "page": "connection-form", "edits": "c-1" })),
                    Platform::Linux
                ),
                "page:connection-form:c-1"
            );
        }

        #[test]
        fn writes_the_rest_as_json_stringify_does() {
            let collection =
                shows(json!({ "kind": "collection", "connection": "c-1", "database": "shop", "collection": "orders" }));
            assert_eq!(target_key(&collection, Platform::Linux), r#"collection:["c-1","shop","orders"]"#);
            let keys = shows(json!({ "kind": "keys", "connection": "c-2", "database": 0, "separator": ":" }));
            assert_eq!(target_key(&keys, Platform::Linux), r#"keys:["c-2",0,""]"#);
            let key =
                shows(json!({ "kind": "key", "connection": "c-2", "database": 1, "key": "ab", "separator": ":" }));
            assert_eq!(target_key(&key, Platform::Linux), r#"key:["c-2",1,"6162"]"#);
        }

        #[test]
        fn tells_ids_apart_by_value_whatever_their_number_type() {
            let document = |id_json: &str| {
                shows(
                    json!({ "kind": "document", "connection": "c", "database": "d", "collection": "o", "id": "7", "idJson": id_json }),
                )
            };
            let one = target_key(&document(r#"{"$numberInt":"7"}"#), Platform::Linux);
            assert_eq!(one, target_key(&document(r#"{"$numberDouble":"7.0"}"#), Platform::Linux));
            assert_eq!(one, r#"document:["c","d","o","number:7"]"#);
        }

        #[test]
        fn folds_the_case_of_a_playground_file_on_windows_and_macos() {
            let playground =
                shows(json!({ "kind": "playground", "connection": "c", "title": "a.js", "file": "C:/Q/A.js" }));
            assert_eq!(target_key(&playground, Platform::Windows), r"playground:c:\q\a.js");
            assert_eq!(target_key(&playground, Platform::Linux), "playground:C:/Q/A.js");
        }
    }

    mod the_number_value {
        use super::*;

        #[test]
        fn writes_a_number_once_whatever_its_form() {
            assert_eq!(number_value("007.50"), "7.5");
            assert_eq!(number_value("-0"), "0");
            assert_eq!(number_value("7e0"), "7");
            assert_eq!(number_value("x"), "NaN");
        }
    }

    mod the_places {
        use super::*;

        fn place(shows: &str) -> NavPlace {
            NavPlace { shows: shows.to_owned(), path: shows.to_owned(), page: None, connection: None, section: None }
        }

        #[test]
        fn drop_those_ahead_and_keep_one_of_the_same_twice() {
            let history = NavHistory { places: vec![place("a"), place("b"), place("c")], index: 1 };
            let visited = visit(&history, place("d"));
            assert_eq!(visited.places.iter().map(|each| each.shows.as_str()).collect::<Vec<_>>(), ["a", "b", "d"]);
            assert_eq!(visited.index, 2);
            assert_eq!(visit(&visited, place("d")), visited);
        }
    }
}
