//! Ported from `src/features/nav/back.ts`
//! Feature: nav.back. Back and Forward through the places shown, as a browser does. A place is a tab and the section
//! shown; the list is for one run, keeps the last 100 places, and Back and Forward move in it without adding to it.

use super::types::{NavInput, SavedConnection, app_plan, app_step, find_connection, nav_input, start_args};
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};
use datardo_shared::state::nav::{NavHistory, NavPlace};
use serde_json::json;

/// How many places the list keeps (Datardo's choice).
pub const HISTORY_LIMIT: usize = 100;

/// Which way to go.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HistoryDirection {
    /// Back.
    Back,
    /// Forward.
    Forward,
}

/// The place at an index of the list, when there is one.
fn place_at(history: &NavHistory, index: i64) -> Option<&NavPlace> {
    usize::try_from(index).ok().and_then(|index| history.places.get(index))
}

fn is_same_place(one: Option<&NavPlace>, other: &NavPlace) -> bool {
    one.is_some_and(|one| one.shows == other.shows && one.section == other.section)
}

/// The list after a place is visited: the places ahead are dropped, the same place twice in a row is kept once, and
/// the oldest go first beyond 100.
#[must_use]
pub fn visit(history: &NavHistory, place: NavPlace) -> NavHistory {
    if is_same_place(place_at(history, history.index), &place) {
        return history.clone();
    }
    let kept = usize::try_from(history.index.saturating_add(1)).unwrap_or(0).min(history.places.len());
    let mut places: Vec<NavPlace> = history.places[..kept].to_vec();
    places.push(place);
    let places = places.split_off(places.len().saturating_sub(HISTORY_LIMIT));
    let index = i64::try_from(places.len()).unwrap_or(i64::MAX) - 1;
    NavHistory { places, index }
}

/// Whether a place can still be opened: a place of a connection that was removed cannot.
#[must_use]
pub fn is_reachable(place: &NavPlace, connections: &[SavedConnection]) -> bool {
    place.connection.is_none() || find_connection(connections, place.connection.as_ref()).is_some()
}

/// The list without the places that cannot be opened any more, with the place shown kept where it was.
#[must_use]
pub fn without_unreachable(history: &NavHistory, connections: &[SavedConnection]) -> NavHistory {
    let kept: Vec<NavPlace> = history.places.iter().filter(|place| is_reachable(place, connections)).cloned().collect();
    let before = usize::try_from(history.index.saturating_add(1)).unwrap_or(0).min(history.places.len());
    let shown_before = history.places[..before].iter().filter(|place| is_reachable(place, connections)).count();
    NavHistory { places: kept, index: i64::try_from(shown_before).unwrap_or(i64::MAX).saturating_sub(1).max(0) }
}

/// The index of the place Back or Forward goes to, skipping those that cannot be opened; `None` when none.
#[must_use]
pub fn destination(
    history: &NavHistory,
    direction: HistoryDirection,
    connections: &[SavedConnection],
) -> Option<usize> {
    let step = if direction == HistoryDirection::Back { -1 } else { 1 };
    let mut index = history.index + step;
    while let Some(place) = place_at(history, index) {
        if is_reachable(place, connections) {
            return usize::try_from(index).ok();
        }
        index += step;
    }
    None
}

/// Whether Back, or Forward, has a place to go to.
#[must_use]
pub fn can_go(input: &NavInput, direction: HistoryDirection) -> bool {
    destination(&input.nav.history, direction, &input.connections).is_some()
}

/// The plan for the nav input given; nothing when there is no place to go to.
#[must_use]
pub fn plan_for(input: &NavInput, answers: &Answers) -> Outcome {
    let forward = start_args(answers).get("direction").and_then(|direction| direction.as_str()) == Some("forward");
    let direction = if forward { HistoryDirection::Forward } else { HistoryDirection::Back };
    let title = if forward { "Forward" } else { "Back" };
    let found = destination(&input.nav.history, direction, &input.connections)
        .and_then(|index| input.nav.history.places.get(index).map(|place| (index, place)));
    let Some((index, place)) = found else {
        return run(app_plan(title, Vec::new(), Vec::new()));
    };
    let words = format!("go {} to {}", if forward { "forward" } else { "back" }, place.path);
    run(app_plan(title, vec![app_step(&words, "nav.go-to-place", json!({ "index": index }))], Vec::new()))
}

/// Goes back or forward: `args.direction` is `back` or `forward`.
///
/// # Errors
/// Never: the TypeScript throws nothing.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    Ok(plan_for(&nav_input(&context.state), answers))
}

/// The feature, as the runner starts it.
pub const BACK: OperationFeature = OperationFeature { id: "nav.back", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod nav_back {
        use super::super::*;
        use crate::nav::testing::{input, local, nav_with, outcome_json, staging};
        use datardo_shared::feature::first_answers;
        use datardo_shared::ids::ConnectionId;
        use datardo_shared::state::nav::{NavState, home_place};

        fn place(name: &str) -> NavPlace {
            NavPlace {
                shows: format!("collection:{name}"),
                path: format!("Local / shop / {name}"),
                page: None,
                connection: Some(local().id),
                section: None,
            }
        }

        fn in_section(name: &str, section: &str) -> NavPlace {
            NavPlace { section: Some(section.to_owned()), ..place(name) }
        }

        fn visited(places: &[NavPlace]) -> NavHistory {
            places
                .iter()
                .fold(NavHistory { places: Vec::new(), index: -1 }, |history, place| visit(&history, place.clone()))
        }

        fn back(history: NavHistory) -> NavHistory {
            match destination(&history, HistoryDirection::Back, &[local(), staging()]) {
                None => history,
                Some(index) => NavHistory { index: i64::try_from(index).unwrap(), ..history },
            }
        }

        fn shown(history: &NavHistory) -> &NavPlace {
            place_at(history, history.index).unwrap()
        }

        #[test]
        fn after_orders_users_and_home_back_makes_users_active_back_again_orders_forward_users() {
            let mut history = visited(&[place("orders"), place("users"), home_place()]);
            history = back(history);
            assert_eq!(shown(&history), &place("users"));
            history = back(history);
            assert_eq!(shown(&history), &place("orders"));
            let forward = destination(&history, HistoryDirection::Forward, &[local()]);
            assert_eq!(forward.map(|index| &history.places[index]), Some(&place("users")));
        }

        #[test]
        fn a_change_of_section_is_a_place_back_from_indexes_shows_schema_then_documents() {
            let mut history = visited(&[
                in_section("orders", "Documents"),
                in_section("orders", "Schema"),
                in_section("orders", "Indexes"),
            ]);
            history = back(history);
            assert_eq!(shown(&history).section.as_deref(), Some("Schema"));
            history = back(history);
            assert_eq!(shown(&history).section.as_deref(), Some("Documents"));
        }

        #[test]
        fn the_same_place_twice_in_a_row_is_kept_once() {
            assert_eq!(visited(&[place("orders"), place("orders"), place("orders")]).places.len(), 1);
        }

        #[test]
        fn after_orders_users_back_and_then_products_forward_is_disabled() {
            let history = visit(&back(visited(&[place("orders"), place("users")])), place("products"));
            assert_eq!(history.places, vec![place("orders"), place("products")]);
            assert_eq!(destination(&history, HistoryDirection::Forward, &[local()]), None);
        }

        #[test]
        fn plans_going_back_to_the_place_as_its_path_says() {
            let nav = NavInput {
                connections: vec![local()],
                nav: NavState { history: visited(&[place("orders"), place("users")]), ..nav_with() },
                ..input()
            };
            let outcome = outcome_json(&plan_for(&nav, &first_answers(serde_json::json!({ "direction": "back" }))));
            assert_eq!(
                outcome["plan"]["steps"],
                serde_json::json!([{
                    "kind": "app",
                    "text": "go back to Local / shop / orders",
                    "action": "nav.go-to-place",
                    "args": { "index": 0 }
                }])
            );
        }

        /// The TypeScript also reads the scope bar, which the window draws (D76).
        #[test]
        fn right_after_datardo_starts_back_and_forward_are_both_disabled() {
            let nav = input();
            assert!(!can_go(&nav, HistoryDirection::Back));
            assert!(!can_go(&nav, HistoryDirection::Forward));
            let outcome = outcome_json(&plan_for(&nav, &first_answers(serde_json::json!({ "direction": "back" }))));
            assert_eq!(outcome["plan"]["steps"], serde_json::json!([]));
        }

        #[test]
        fn never_stops_on_a_place_of_a_connection_that_was_removed() {
            let of_staging = NavPlace {
                connection: Some(staging().id),
                shows: "collection:staging-accounts".to_owned(),
                ..place("accounts")
            };
            let history = visited(&[place("orders"), of_staging, place("users")]);
            assert_eq!(destination(&history, HistoryDirection::Back, &[local()]), Some(0));
            assert_eq!(without_unreachable(&history, &[local()]).places, vec![place("orders"), place("users")]);
        }

        #[test]
        fn keeps_the_last_100_places_the_101st_makes_the_first_unreachable() {
            let places: Vec<NavPlace> = (0..101)
                .map(|index| NavPlace { connection: Some(ConnectionId::from("local")), ..place(&format!("c{index}")) })
                .collect();
            let mut history = visited(&places);
            assert_eq!(history.places.len(), 100);
            for _press in 0..100 {
                history = back(history);
            }
            assert_eq!(shown(&history), &places[1]);
        }
    }
}
