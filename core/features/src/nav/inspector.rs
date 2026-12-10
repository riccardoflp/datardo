//! Ported from `src/features/nav/inspector.ts`
//! Feature: nav.inspector. The inspector island, at the right of the main island, for the thing selected in the page,
//! and, beside the table of a collection, for the formatting rules that color it. It belongs to the window, not to a
//! tab: whether the user hid it and the view chosen are one choice for every tab; what it shows follows the active
//! tab.

use super::types::{ActiveTab, NavInput};
use datardo_shared::state::nav::InspectorView as ChosenView;
use datardo_shared::state::tabs::TabShows;

/// Whether the page of the active tab has something to inspect: a page with nothing to inspect gives no inspection.
/// A collection tab always has (`document.inspect`): the main process has no inspection of the window's page, and
/// offers `nav.toggle-inspector` on these.
#[must_use]
pub fn has_something_to_inspect(tab: &ActiveTab) -> bool {
    tab.inspection.is_some() || matches!(tab.shows, TabShows::Collection { .. })
}

/// Whether the page of the active tab offers the Formatting view: the Documents section of a collection tab, in
/// **Find** and in **Aggregate** (`table.formatting`).
#[must_use]
pub fn offers_formatting(tab: &ActiveTab) -> bool {
    matches!(tab.shows, TabShows::Collection { .. }) && tab.section.as_deref().unwrap_or("documents") == "documents"
}

/// The view the island shows: Formatting when it is chosen and the page offers it, else the selection.
#[must_use]
pub fn shown_view(input: &NavInput) -> ChosenView {
    if input.nav.inspector_view == ChosenView::Formatting && offers_formatting(&input.active_tab) {
        ChosenView::Formatting
    } else {
        ChosenView::Selection
    }
}

/// Whether the island has something to show on the page of the active tab: the Formatting view, or what is selected
/// there (one thing or several, or the read of it that failed). With nothing selected the page takes its room.
fn has_something_to_show(input: &NavInput) -> bool {
    if shown_view(input) == ChosenView::Formatting {
        return true;
    }
    input.active_tab.inspection.as_ref().is_some_and(|inspection| inspection.selected > 0 || inspection.error.is_some())
}

/// Whether the inspector island is wanted: the page has something to inspect, the user did not hide it, and something
/// is selected or the Formatting view is shown.
#[must_use]
pub fn is_inspector_wanted(input: &NavInput) -> bool {
    has_something_to_inspect(&input.active_tab) && !input.nav.inspector_hidden && has_something_to_show(input)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::nav::testing::{input, keys_of, local, nav_with, orders_tab};
    use crate::nav::types::Inspection;
    use datardo_shared::state::nav::NavState;

    fn empty_inspection(count: u32, line: &str) -> Inspection {
        Inspection { selected: count, title: None, empty_line: line.to_owned(), loading_since: None, error: None }
    }

    fn keys_tab() -> ActiveTab {
        ActiveTab { inspection: Some(empty_inspection(0, "")), ..ActiveTab::of(keys_of(&local(), 0, None)) }
    }

    mod nav_inspector {
        use super::*;

        #[test]
        fn on_home_is_not_shown_and_neither_show_inspector_nor_hide_inspector_is_offered() {
            assert!(!is_inspector_wanted(&input()));
            assert!(!crate::nav::toggle_inspector::is_offered(&input()));
        }

        #[test]
        fn on_a_collection_tab_with_no_row_selected_is_not_shown_and_the_page_takes_its_room() {
            assert!(!is_inspector_wanted(&NavInput {
                connections: vec![local()],
                active_tab: orders_tab(),
                ..input()
            }));
            assert!(!is_inspector_wanted(&NavInput { active_tab: keys_tab(), ..input() }));
        }

        #[test]
        fn selecting_a_row_shows_it_and_so_does_the_formatting_view_with_nothing_selected() {
            let mut keys = keys_tab();
            keys.inspection = Some(empty_inspection(1, ""));
            assert!(is_inspector_wanted(&NavInput { active_tab: keys, ..input() }));
            let mut orders = orders_tab();
            orders.inspection = Some(empty_inspection(3, "Select a document to see it here."));
            assert!(is_inspector_wanted(&NavInput { active_tab: orders, ..input() }));
            let nav = NavState { inspector_view: ChosenView::Formatting, ..nav_with() };
            assert!(is_inspector_wanted(&NavInput { active_tab: orders_tab(), nav, ..input() }));
        }

        #[test]
        fn hidden_by_the_user_stays_hidden_on_every_tab_with_something_to_inspect() {
            let hidden = NavState { inspector_hidden: true, ..nav_with() };
            let mut keys = keys_tab();
            keys.inspection = Some(empty_inspection(1, ""));
            for tab in [orders_tab(), keys] {
                assert!(!is_inspector_wanted(&NavInput { active_tab: tab, nav: hidden.clone(), ..input() }));
            }
        }

        #[test]
        fn offers_formatting_on_the_documents_section_of_shop_orders_and_not_on_a_keys_tab_or_the_indexes_section() {
            assert!(offers_formatting(&orders_tab()));
            assert!(!offers_formatting(&keys_tab()));
            assert!(!offers_formatting(&ActiveTab { section: Some("indexes".to_owned()), ..orders_tab() }));
            let found = NavInput { connections: vec![local()], active_tab: orders_tab(), ..input() };
            assert_eq!(shown_view(&found), ChosenView::Selection);
        }

        #[test]
        fn with_formatting_chosen_shows_the_formatting_view_on_shop_orders_and_the_selection_on_a_keys_tab() {
            let nav = NavState { inspector_view: ChosenView::Formatting, ..nav_with() };
            let keys = NavInput { active_tab: keys_tab(), nav: nav.clone(), ..input() };
            assert_eq!(shown_view(&keys), ChosenView::Selection);
            let orders = NavInput { active_tab: orders_tab(), nav, ..input() };
            assert_eq!(shown_view(&orders), ChosenView::Formatting);
        }

        #[test]
        fn hidden_by_the_user_it_is_not_shown_on_the_formatting_view_either() {
            let nav = NavState { inspector_hidden: true, inspector_view: ChosenView::Formatting, ..nav_with() };
            assert!(!is_inspector_wanted(&NavInput { active_tab: orders_tab(), nav, ..input() }));
        }
    }

    mod nav_layout {
        use super::*;
        use crate::nav::layout::{WantedIsland, layout};

        #[test]
        fn does_not_mark_an_inspector_island_it_hides_as_hidden_by_the_user() {
            let mut selected = orders_tab();
            selected.inspection = Some(empty_inspection(1, ""));
            let nav = NavInput { active_tab: selected, ..input() };
            let both =
                layout(900.0, WantedIsland { wanted: true, width: 280.0 }, WantedIsland { wanted: true, width: 360.0 });
            assert!(!both.inspector.shown);
            assert!(!nav.nav.inspector_hidden);
            assert!(is_inspector_wanted(&nav));
        }
    }
}
