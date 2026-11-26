//! Ported from `src/features/nav/inspector.ts`
//! Feature: nav.inspector. The inspector island, at the right of the main island, for the thing selected in the page,
//! and, beside the table of a collection, for the formatting rules that color it. It belongs to the window, not to a
//! tab: whether the user hid it and the view chosen are one choice for every tab; what it shows follows the active
//! tab.

use super::text::inspector as text;
use super::types::{ActiveTab, Inspection, NavInput};
use datardo_shared::state::nav::InspectorView as ChosenView;
use datardo_shared::state::tabs::TabShows;
use serde::{Deserialize, Serialize};

/// How long a read runs before the island shows the sign that turns, in ms (Datardo's choice).
pub const LOADING_SIGN_DELAY_MS: u64 = 200;

/// What the island shows under its first row.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", rename_all_fields = "camelCase")]
pub enum InspectorBody {
    /// Nothing is selected.
    NothingSelected {
        /// **Nothing selected**.
        heading: String,
        /// The page's line under it.
        line: String,
    },
    /// Several rows are selected.
    Several {
        /// **3 selected**.
        heading: String,
        /// The page's line under it.
        line: String,
    },
    /// The selected thing is being read.
    Loading {
        /// What the sign says.
        label: String,
        /// How long before the sign shows.
        delay_ms: u64,
    },
    /// The read failed.
    Error {
        /// Its message.
        message: String,
        /// The button.
        retry: String,
    },
    /// One thing selected: the page's feature draws it.
    Selected,
    /// The Formatting view: the formatting rules of the active tab's collection (`table.formatting`).
    Formatting,
}

/// The two views as tabs of the first row, on a page that offers Formatting, the one shown marked.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct InspectorTabs {
    /// *Selection*.
    pub selection: String,
    /// *Formatting*.
    pub formatting: String,
    /// The one shown.
    pub shown: ChosenView,
}

/// Why the island is not shown.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[allow(missing_docs)]
pub enum NotShownWhy {
    NothingToInspect,
    HiddenByUser,
}

/// The button that hides the island.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct HideButton {
    /// *Hide inspector*.
    pub label: String,
    /// `nav.toggle-inspector`.
    pub feature: String,
}

/// The inspector island: not shown, or shown with its first row and its body.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum InspectorView {
    /// Not shown.
    NotShown {
        /// Why.
        why: NotShownWhy,
    },
    /// Shown.
    Shown {
        /// What its first row says of one selected thing.
        title: String,
        /// The button that hides it.
        hide: HideButton,
        /// On a page that offers Formatting: the views as tabs; what is selected is then the first line of Selection.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        views: Option<InspectorTabs>,
        /// What it shows.
        body: InspectorBody,
    },
}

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

/// Whether the inspector island is wanted: the page has something to inspect and the user did not hide it.
#[must_use]
pub fn is_inspector_wanted(input: &NavInput) -> bool {
    has_something_to_inspect(&input.active_tab) && !input.nav.inspector_hidden
}

/// What the inspector island shows; whether a narrow window leaves it room is `nav.layout`'s.
#[must_use]
pub fn view(input: &NavInput) -> InspectorView {
    let Some(inspection) = &input.active_tab.inspection else {
        return InspectorView::NotShown { why: NotShownWhy::NothingToInspect };
    };
    if input.nav.inspector_hidden {
        return InspectorView::NotShown { why: NotShownWhy::HiddenByUser };
    }
    let views = offers_formatting(&input.active_tab).then(|| InspectorTabs {
        selection: text::SELECTION.to_owned(),
        formatting: text::FORMATTING.to_owned(),
        shown: shown_view(input),
    });
    let formatting = views.as_ref().is_some_and(|views| views.shown == ChosenView::Formatting);
    InspectorView::Shown {
        title: if inspection.selected == 1 { inspection.title.clone().unwrap_or_default() } else { String::new() },
        hide: HideButton { label: text::HIDE.to_owned(), feature: "nav.toggle-inspector".to_owned() },
        views,
        body: if formatting { InspectorBody::Formatting } else { body(inspection) },
    }
}

fn body(inspection: &Inspection) -> InspectorBody {
    if let Some(error) = &inspection.error {
        return InspectorBody::Error { message: error.clone(), retry: text::RETRY.to_owned() };
    }
    if inspection.selected == 0 {
        return InspectorBody::NothingSelected {
            heading: text::NOTHING_SELECTED.to_owned(),
            line: inspection.empty_line.clone(),
        };
    }
    if inspection.selected > 1 {
        return InspectorBody::Several {
            heading: text::selected(f64::from(inspection.selected)),
            line: inspection.empty_line.clone(),
        };
    }
    if inspection.loading_since.is_some() {
        return InspectorBody::Loading { label: text::LOADING.to_owned(), delay_ms: LOADING_SIGN_DELAY_MS };
    }
    InspectorBody::Selected
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::nav::testing::{input, keys_of, local, nav_with, orders_tab};
    use datardo_shared::state::nav::NavState;

    fn selected(count: u32, title: Option<&str>) -> ActiveTab {
        let mut tab = orders_tab();
        tab.inspection =
            Some(Inspection { selected: count, title: title.map(str::to_owned), ..empty_inspection(0, "") });
        tab
    }

    fn empty_inspection(count: u32, line: &str) -> Inspection {
        Inspection { selected: count, title: None, empty_line: line.to_owned(), loading_since: None, error: None }
    }

    fn keys_tab() -> ActiveTab {
        ActiveTab { inspection: Some(empty_inspection(0, "")), ..ActiveTab::of(keys_of(&local(), 0, None)) }
    }

    fn body_of(view: InspectorView) -> InspectorBody {
        match view {
            InspectorView::Shown { body, .. } => body,
            InspectorView::NotShown { .. } => panic!("Expected the island shown"),
        }
    }

    mod nav_inspector {
        use super::*;

        #[test]
        fn on_a_collection_tab_with_no_row_selected_reads_nothing_selected_and_select_a_document_to_see_it_here() {
            let found = view(&NavInput { connections: vec![local()], active_tab: orders_tab(), ..input() });
            let InspectorView::Shown { hide, body, .. } = found else { panic!("Expected the island shown") };
            assert_eq!(hide.label, "Hide inspector");
            assert_eq!(
                body,
                InspectorBody::NothingSelected {
                    heading: "Nothing selected".to_owned(),
                    line: "Select a document to see it here.".to_owned()
                }
            );
        }

        #[test]
        fn shows_what_the_active_tab_has_selected() {
            let found = view(&NavInput {
                connections: vec![local()],
                active_tab: selected(1, Some("orders · 65f1…a2c")),
                ..input()
            });
            let InspectorView::Shown { title, body, .. } = found else { panic!("Expected the island shown") };
            assert_eq!(title, "orders · 65f1…a2c");
            assert_eq!(body, InspectorBody::Selected);
        }

        #[test]
        fn selecting_three_rows_reads_3_selected() {
            let mut three = orders_tab();
            three.inspection = Some(empty_inspection(3, "Select a document to see it here."));
            let found = body_of(view(&NavInput { connections: vec![local()], active_tab: three, ..input() }));
            assert!(matches!(found, InspectorBody::Several { heading, .. } if heading == "3 selected"));
        }

        #[test]
        fn on_home_is_not_shown_and_neither_show_inspector_nor_hide_inspector_is_offered() {
            assert_eq!(view(&input()), InspectorView::NotShown { why: NotShownWhy::NothingToInspect });
            assert!(!crate::nav::toggle_inspector::is_offered(&input()));
        }

        #[test]
        fn hidden_by_the_user_stays_hidden_on_every_tab_with_something_to_inspect() {
            let hidden = NavState { inspector_hidden: true, ..nav_with() };
            let mut keys = keys_tab();
            keys.inspection = Some(empty_inspection(1, ""));
            for tab in [orders_tab(), keys] {
                let found = view(&NavInput { active_tab: tab, nav: hidden.clone(), ..input() });
                assert_eq!(found, InspectorView::NotShown { why: NotShownWhy::HiddenByUser });
            }
        }

        #[test]
        fn shows_the_sign_that_turns_only_after_200_ms_of_loading() {
            let mut loading = orders_tab();
            loading.inspection = Some(Inspection { loading_since: Some(0.0), ..empty_inspection(1, "") });
            let found = body_of(view(&NavInput { active_tab: loading, ..input() }));
            assert_eq!(found, InspectorBody::Loading { label: "Loading".to_owned(), delay_ms: LOADING_SIGN_DELAY_MS });
            assert_eq!(LOADING_SIGN_DELAY_MS, 200);
        }

        #[test]
        fn shows_the_message_of_a_read_that_failed_with_retry() {
            let mut failed = orders_tab();
            failed.inspection =
                Some(Inspection { error: Some("The server stopped answering.".to_owned()), ..empty_inspection(1, "") });
            let found = body_of(view(&NavInput { active_tab: failed, ..input() }));
            assert!(matches!(found, InspectorBody::Error { retry, .. } if retry == "Retry"));
        }

        #[test]
        fn on_the_documents_section_of_shop_orders_the_first_row_reads_selection_and_formatting_on_a_keys_tab_and_on_the_indexes_section_it_has_no_tabs()
         {
            let found = view(&NavInput { connections: vec![local()], active_tab: orders_tab(), ..input() });
            let InspectorView::Shown { views, .. } = found else { panic!("Expected the island shown") };
            assert_eq!(
                views,
                Some(InspectorTabs {
                    selection: "Selection".to_owned(),
                    formatting: "Formatting".to_owned(),
                    shown: ChosenView::Selection
                })
            );
            let keys = view(&NavInput { active_tab: keys_tab(), ..input() });
            assert!(matches!(keys, InspectorView::Shown { views: None, .. }));
            let indexes = ActiveTab { section: Some("indexes".to_owned()), ..orders_tab() };
            let found = view(&NavInput { connections: vec![local()], active_tab: indexes, ..input() });
            assert!(matches!(found, InspectorView::Shown { views: None, .. }));
        }

        #[test]
        fn with_formatting_chosen_the_island_shows_the_formatting_view_whatever_is_selected() {
            let nav = NavState { inspector_view: ChosenView::Formatting, ..nav_with() };
            let found = view(&NavInput { active_tab: selected(1, Some("orders · 1")), nav, ..input() });
            let InspectorView::Shown { views, body, .. } = found else { panic!("Expected the island shown") };
            assert_eq!(views.unwrap().shown, ChosenView::Formatting);
            assert_eq!(body, InspectorBody::Formatting);
        }

        #[test]
        fn with_formatting_chosen_a_keys_tab_shows_the_selection_and_shop_orders_the_formatting_view_again() {
            let nav = NavState { inspector_view: ChosenView::Formatting, ..nav_with() };
            let keys = body_of(view(&NavInput { active_tab: keys_tab(), nav: nav.clone(), ..input() }));
            assert!(matches!(keys, InspectorBody::NothingSelected { .. }));
            let orders = body_of(view(&NavInput { active_tab: orders_tab(), nav, ..input() }));
            assert_eq!(orders, InspectorBody::Formatting);
        }

        #[test]
        fn hidden_by_the_user_it_is_not_shown_on_the_formatting_view_either() {
            let nav = NavState { inspector_hidden: true, inspector_view: ChosenView::Formatting, ..nav_with() };
            let found = view(&NavInput { active_tab: orders_tab(), nav, ..input() });
            assert_eq!(found, InspectorView::NotShown { why: NotShownWhy::HiddenByUser });
        }
    }

    mod nav_layout {
        use super::*;
        use crate::nav::layout::{WantedIsland, layout};

        #[test]
        fn does_not_mark_an_inspector_island_it_hides_as_hidden_by_the_user() {
            let nav = NavInput { active_tab: orders_tab(), ..input() };
            let both =
                layout(900.0, WantedIsland { wanted: true, width: 280.0 }, WantedIsland { wanted: true, width: 360.0 });
            assert!(!both.inspector.shown);
            assert!(!nav.nav.inspector_hidden);
            assert!(is_inspector_wanted(&nav));
        }
    }
}
