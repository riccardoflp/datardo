//! Ported from `src/features/home/connections.ts`
//! Feature: home.connections
//!
//! Every saved connection in its folder: first those in no folder, under no heading; then a group for each folder, the
//! folders sorted by name, with the number of their cards shown. A folder with no card left after the filter is not
//! shown; while a filter is on, every group with a card left is expanded.

use super::card::{CardInput, CardView, view as card_view};
use super::filter::{Filtered, filter_connections};
use super::text;
use crate::nav::current_connection::current_of;
use crate::nav::types::nav_input;
use datardo_shared::connection::ConnectionView;
use datardo_shared::js::{folded_character, is_mark, js_trim, locale_compare};
use datardo_shared::state::AppState;
use serde::Serialize;
use std::cmp::Ordering;

/// A group of cards: the loose ones (no folder) or the cards of one folder.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CardGroup {
    /// The folder; none for the connections in no folder, which have no heading.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// The heading: the name of the folder and the number of its cards shown (`Live 1`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub heading: Option<String>,
    /// The number of its cards shown.
    pub count: usize,
    /// Whether it is collapsed.
    pub collapsed: bool,
    /// The cards; empty while the group is collapsed.
    pub cards: Vec<CardView>,
    /// The label of the menu of its folder.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub menu_label: Option<String>,
}

/// **Connections**, with the filter applied.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionsView<'a> {
    /// *Connections*.
    pub heading: String,
    /// The groups, in order.
    pub groups: Vec<CardGroup>,
    /// What the filter gives.
    pub filtered: Filtered<'a>,
    /// *No connection matches "\<text\>".*, when the filter leaves no card.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub no_match: Option<String>,
}

/// What the part is drawn from: the app's state, and the text typed in the filter (which is not remembered).
#[derive(Clone, Copy, Debug)]
pub struct ConnectionsInput<'a> {
    /// The app's state.
    pub state: &'a AppState,
    /// The text typed in the filter.
    pub typed: &'a str,
}

fn is_loose(connection: &ConnectionView) -> bool {
    connection.saved.folder.as_deref().is_none_or(str::is_empty)
}

/// The connections of each folder, the folders in the order they are first met.
fn by_folder<'a>(shown: &[&'a ConnectionView]) -> Vec<(&'a str, Vec<&'a ConnectionView>)> {
    let mut folders: Vec<(&'a str, Vec<&'a ConnectionView>)> = Vec::new();
    for connection in shown {
        let Some(folder) = connection.saved.folder.as_deref().filter(|folder| !folder.is_empty()) else {
            continue;
        };
        match folders.iter_mut().find(|(each, _)| *each == folder) {
            Some((_, members)) => members.push(connection),
            None => folders.push((folder, vec![connection])),
        }
    }
    folders
}

/// What is compared of a text at the level of `sensitivity: 'base'` with `numeric: true`: each character without its
/// accents and its case, and each run of ASCII digits as one number.
enum BasePart {
    /// A character, folded.
    Character(char),
    /// A run of digits without its leading zeros.
    Number(String),
}

fn base_parts(text: &str) -> Vec<BasePart> {
    let folded: String = text
        .chars()
        .filter(|character| !matches!(u32::from(*character), 0..=8 | 14..=31 | 127) && !is_mark(*character))
        .map(folded_character)
        .collect();
    let mut parts = Vec::new();
    let mut digits = String::new();
    for character in folded.chars() {
        if character.is_ascii_digit() {
            digits.push(character);
            continue;
        }
        if !digits.is_empty() {
            parts.push(BasePart::Number(digits.trim_start_matches('0').to_owned()));
            digits.clear();
        }
        parts.push(BasePart::Character(character));
    }
    if !digits.is_empty() {
        parts.push(BasePart::Number(digits.trim_start_matches('0').to_owned()));
    }
    parts
}

fn compare_parts(one: &BasePart, other: &BasePart) -> Ordering {
    let text = |character: &char| character.to_string();
    match (one, other) {
        (BasePart::Number(one), BasePart::Number(other)) => one.len().cmp(&other.len()).then_with(|| one.cmp(other)),
        // A number sorts where its digits do among the other characters.
        (BasePart::Number(_), BasePart::Character(character)) => locale_compare("0", &text(character)),
        (BasePart::Character(character), BasePart::Number(_)) => locale_compare(&text(character), "0"),
        (BasePart::Character(one), BasePart::Character(other)) => locale_compare(&text(one), &text(other)),
    }
}

/// An approximation of `first.localeCompare(second, 'en', { sensitivity: 'base', numeric: true })`, from the
/// collation of [`locale_compare`]: without regard to accents and case, the numbers read as numbers (`Dev 2` before
/// `Dev 10`). `datardo_shared::js` has no such comparison yet.
fn base_numeric_compare(first: &str, second: &str) -> Ordering {
    let (first, second) = (base_parts(first), base_parts(second));
    first
        .iter()
        .zip(second.iter())
        .map(|(one, other)| compare_parts(one, other))
        .find(|order| order.is_ne())
        .unwrap_or_else(|| first.len().cmp(&second.len()))
}

fn by_name(first: &str, second: &str) -> Ordering {
    base_numeric_compare(first, second).then_with(|| locale_compare(first, second))
}

/// The groups of **Connections**, in order, with the cards each shows.
#[must_use]
pub fn view<'a>(input: &ConnectionsInput<'a>) -> ConnectionsView<'a> {
    let ConnectionsInput { state, typed } = *input;
    let filtered = filter_connections(typed, state.palette.home.engine, &state.connections.saved);
    let nav = nav_input(state);
    let current = current_of(&nav).map(|connection| connection.id.clone());
    let card = |connection: &ConnectionView| -> CardView {
        card_view(&CardInput { connections: &state.connections, current: current.as_ref(), connection })
    };
    let filtering = !js_trim(typed).is_empty();
    let loose: Vec<&ConnectionView> =
        filtered.shown.iter().copied().filter(|connection| is_loose(connection)).collect();
    let mut folders = by_folder(&filtered.shown);
    folders.sort_by(|(first, _), (second, _)| by_name(first, second));
    let mut groups = Vec::new();
    if !loose.is_empty() {
        groups.push(CardGroup {
            folder: None,
            heading: None,
            count: loose.len(),
            collapsed: false,
            cards: loose.iter().map(|connection| card(connection)).collect(),
            menu_label: None,
        });
    }
    for (folder, members) in folders {
        let collapsed = !filtering && state.palette.home.collapsed.iter().any(|each| each == folder);
        groups.push(CardGroup {
            folder: Some(folder.to_owned()),
            heading: Some(text::connections::folder(folder, members.len() as f64)),
            count: members.len(),
            collapsed,
            cards: if collapsed { Vec::new() } else { members.iter().map(|connection| card(connection)).collect() },
            menu_label: Some(text::connections::folder_menu(folder)),
        });
    }
    let no_match = (filtered.shown.is_empty() && !state.connections.saved.is_empty())
        .then(|| text::filter::no_match(js_trim(typed)));
    ConnectionsView { heading: text::connections::HEADING.to_owned(), groups, filtered, no_match }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tab::testing::{local, saved};
    use datardo_shared::color::ConnectionColor;
    use datardo_shared::connection::{SshAuthentication, SshSettings};
    use datardo_shared::engine_request::EngineName;
    use datardo_shared::state::initial_state;

    fn production() -> ConnectionView {
        let mut connection = saved("production", "Production", EngineName::Mongodb);
        connection.saved.folder = Some("Live".to_owned());
        connection.saved.color = ConnectionColor::from_kept("red");
        connection.saved.read_only = true;
        connection.saved.hosts = "db1.example.com:27017,db2.example.com:27017".to_owned();
        connection.saved.ssh = Some(SshSettings {
            host: "bastion.example.com".to_owned(),
            port: 22,
            username: "deploy".to_owned(),
            authentication: SshAuthentication::Agent,
            private_key_file: None,
        });
        connection
    }

    fn staging_dev() -> ConnectionView {
        let mut connection = saved("staging", "Staging", EngineName::Mongodb);
        connection.saved.folder = Some("Dev".to_owned());
        connection.saved.hosts = "staging.example.com:27017".to_owned();
        connection
    }

    fn cache_local() -> ConnectionView {
        saved("cache-local", "Cache local", EngineName::Redis)
    }

    fn cards() -> Vec<ConnectionView> {
        vec![production(), staging_dev(), local(), cache_local()]
    }

    /// The app's state with these connections saved, nothing open, nothing connected (`harness` of the palette).
    fn harness(connections: Vec<ConnectionView>) -> AppState {
        let mut state = initial_state();
        state.connections.loaded = true;
        state.connections.saved = connections;
        state
    }

    fn groups(state: &AppState, typed: &str) -> Vec<(String, Vec<String>)> {
        view(&ConnectionsInput { state, typed })
            .groups
            .into_iter()
            .map(|group| (group.heading.unwrap_or_default(), group.cards.into_iter().map(|card| card.name).collect()))
            .collect()
    }

    fn named(heading: &str, names: &[&str]) -> (String, Vec<String>) {
        (heading.to_owned(), names.iter().map(|name| (*name).to_owned()).collect())
    }

    mod home_connections {
        use super::*;

        #[test]
        fn shows_local_and_cache_local_under_no_heading_then_the_groups_dev_and_live_in_this_order() {
            assert_eq!(
                groups(&harness(cards()), ""),
                vec![
                    named("", &["Local", "Cache local"]),
                    named("Dev 1", &["Staging"]),
                    named("Live 1", &["Production"])
                ]
            );
        }

        #[test]
        fn with_no_folder_at_all_the_cards_are_shown_with_no_other_heading() {
            assert_eq!(groups(&harness(vec![local(), cache_local()]), ""), vec![named("", &["Local", "Cache local"])]);
        }

        #[test]
        fn a_click_on_live_hides_its_cards_and_shows_live_1_with_live_collapsed_prod_shows_production() {
            let mut state = harness(cards());
            // What `home.show` with `{ folder: 'Live', collapsed: true }` remembers.
            state.palette.home.collapsed = vec!["Live".to_owned()];
            assert_eq!(groups(&state, "").last(), Some(&named("Live 1", &[])));
            assert_eq!(groups(&state, "prod"), vec![named("Live 1", &["Production"])]);
        }

        #[test]
        fn a_folder_none_of_whose_connections_passes_the_filter_is_not_shown() {
            assert_eq!(groups(&harness(cards()), "staging"), vec![named("Dev 1", &["Staging"])]);
        }

        #[test]
        fn the_card_of_the_current_connection_is_marked() {
            let mut state = harness(cards());
            state.nav.current = Some(local().saved.id);
            let marked: Vec<String> = view(&ConnectionsInput { state: &state, typed: "" })
                .groups
                .into_iter()
                .flat_map(|group| group.cards.into_iter().filter(|card| card.current).map(|card| card.name))
                .collect();
            assert_eq!(marked, vec!["Local"]);
        }
    }

    mod by_name_order {
        use super::*;

        /// Datardo's own check of the comparison that stands for `localeCompare` with `numeric` and `base`.
        #[test]
        fn sorts_folders_without_regard_to_case_and_accents_with_numbers_as_numbers() {
            let mut folders = vec!["dev 10", "Dev 2", "Éte", "ete", "archive", "Dev 02", "a-1", "a1"];
            folders.sort_by(|first, second| by_name(first, second));
            assert_eq!(folders, vec!["a-1", "a1", "archive", "Dev 02", "Dev 2", "dev 10", "ete", "Éte"]);
        }
    }
}
