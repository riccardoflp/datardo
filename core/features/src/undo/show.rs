//! Ported from `src/features/undo/show.ts`
//! Feature: undo.show — the **Undo history** page: the recorded operations of every connection, newest first, with
//! what each one did and the space it takes; from here an operation is undone, inspected or removed.
//!
//! The TypeScript wrote the times of the page in the local time of its process; here the zone is given in
//! [`ShowState::zone`].

use super::state::history::{PageMessage, UndoState};
use super::text::page_text;
use super::types::{UndoEntry, entry_engine, place_text, undo_settings, where_text};
use crate::task::show::size_text;
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{
    After, Answers, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Undo, run,
};
use datardo_shared::js::js_trim;
use datardo_shared::json::Json;
use datardo_shared::state::settings::SettingsState;
use datardo_shared::state::undo::{DetailsBox, OperationId};
use datardo_shared::zone::{LocalFields, LocalZone};
use serde::Serialize;
use serde_json::json;

/// What the page is drawn from.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ShowState<'a> {
    /// The undo history part of the state.
    pub undo: &'a UndoState,
    /// The saved connections, for the name each has now.
    pub connections: &'a [ConnectionView],
    /// The settings.
    pub settings: &'a SettingsState,
    /// The time, in milliseconds since 1970.
    pub now: f64,
    /// The local time zone the times are written in.
    pub zone: LocalZone,
}

/// A button of the page and the identifier of its control.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct ButtonView {
    /// Its text.
    pub label: String,
    /// The identifier of its control: `undo.revert@table`.
    pub element: &'static str,
    /// Whether it can be clicked.
    pub enabled: bool,
    /// Its tooltip.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
}

/// A text and its tooltip.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct TextView {
    /// The text.
    pub text: String,
    /// Its tooltip.
    pub tooltip: String,
}

/// One operation of the table.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RowView {
    /// The operation.
    pub id: OperationId,
    /// **when**, with the whole date in its tooltip.
    pub when: TextView,
    /// `Local › shop.orders`.
    pub target: String,
    /// Its title.
    pub operation: String,
    /// `1 inserted, 2 updated` or `undone`.
    pub changes: String,
    /// When it was undone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changes_tooltip: Option<String>,
    /// None once undone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<String>,
    /// **Undo**.
    pub undo: ButtonView,
    /// **✕**.
    pub remove: ButtonView,
    /// A click or `Enter` on a row that isn't undone expands it with its details: `undo.details@table`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expand: Option<&'static str>,
    /// Whether it is expanded.
    pub expanded: bool,
    /// What the expanded row shows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details: Option<DetailsBox>,
}

/// The filter of the toolbar.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct FilterView {
    /// Its placeholder.
    pub placeholder: String,
    /// Its text.
    pub value: String,
}

/// **Settings**, which opens the Settings page at the settings of the undo history (`settings.page`).
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct SettingsButton {
    /// Its text.
    pub label: String,
    /// `settings.page`.
    pub feature: &'static str,
    /// `{ group: 'Undo history' }`.
    pub args: Json,
}

/// The toolbar of the page.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolbarView {
    /// The filter.
    pub filter: FilterView,
    /// `12 operations · 3.4 MB of 100 MB`, with the limits in its tooltip.
    pub summary: TextView,
    /// **Undo last change**.
    pub undo_last: ButtonView,
    /// **Settings**.
    pub settings: SettingsButton,
    /// **Clear history…**.
    pub clear: ButtonView,
}

/// The **Undo history** page.
#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct ShowView {
    /// Its title.
    pub title: String,
    /// Its toolbar.
    pub toolbar: ToolbarView,
    /// With `datardo.undo.enabled` off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notice: Option<String>,
    /// The last message of the page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<PageMessage>,
    /// The columns of the table.
    pub columns: Vec<&'static str>,
    /// Why the table is empty.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub empty: Option<String>,
    /// The operations.
    pub rows: Vec<RowView>,
}

/// `String(value).padStart(2, '0')`, `NaN` for a field of an invalid date.
fn two(value: Option<i64>) -> String {
    value.map_or_else(|| "NaN".to_owned(), |value| format!("{value:02}"))
}

fn day_of(date: Option<LocalFields>) -> String {
    format!(
        "{}-{}-{}",
        date.map_or_else(|| "NaN".to_owned(), |date| date.year.to_string()),
        two(date.map(|date| date.month + 1)),
        two(date.map(|date| date.date))
    )
}

/// **when**: today `14:05:09`, yesterday `yesterday 14:05`, older `10-08 14:05`; the tooltip has the whole date.
#[must_use]
pub fn when_text(time: f64, now: f64, zone: &LocalZone) -> TextView {
    let date = zone.fields(time);
    let today = zone.fields(now);
    let yesterday = today
        .and_then(|today| zone.time(today.year, today.month, today.date - 1, 0, 0, 0))
        .and_then(|time| zone.fields(time));
    let minutes = format!("{}:{}", two(date.map(|date| date.hours)), two(date.map(|date| date.minutes)));
    let seconds = format!("{minutes}:{}", two(date.map(|date| date.seconds)));
    let tooltip = format!("{} {seconds}", day_of(date));
    if day_of(date) == day_of(today) {
        return TextView { text: seconds, tooltip };
    }
    if day_of(date) == day_of(yesterday) {
        return TextView { text: page_text::yesterday(&minutes), tooltip };
    }
    TextView {
        text: format!("{}-{} {minutes}", two(date.map(|date| date.month + 1)), two(date.map(|date| date.date))),
        tooltip,
    }
}

/// **changes**: `1 inserted, 2 updated, 3 deleted`, or `1 created, 2 changed, 3 deleted` for keys, without the zeros.
#[must_use]
pub fn changes_text(entry: &UndoEntry) -> String {
    let words = match entry_engine(entry) {
        EngineName::Mongodb => ["inserted", "updated", "deleted"],
        EngineName::Redis => ["created", "changed", "deleted"],
    };
    [entry.inserted, entry.updated, entry.deleted]
        .into_iter()
        .zip(words)
        .filter(|(count, _)| *count > 0)
        .map(|(count, word)| format!("{count} {word}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn connection_name<'a>(state: &ShowState<'a>, entry: &'a UndoEntry) -> &'a str {
    state
        .connections
        .iter()
        .find(|each| each.saved.id == entry.connection)
        .map_or(entry.connection_name.as_str(), |each| each.saved.name.as_str())
}

/// Whether an operation matches the filter: its connection's name, its target without the connection, its title.
#[must_use]
pub fn matches_filter(entry: &UndoEntry, name: &str, filter: &str) -> bool {
    let wanted = js_trim(filter).to_lowercase();
    wanted.is_empty()
        || [name, place_text(entry).as_str(), entry.title.as_str()]
            .iter()
            .any(|text| text.to_lowercase().contains(&wanted))
}

#[allow(clippy::cast_precision_loss)]
fn row_of(state: &ShowState<'_>, entry: &UndoEntry) -> RowView {
    let name = connection_name(state, entry);
    let undone = entry.undone.is_some();
    let undoing = state.undo.undoing.contains(&entry.id);
    let expanded = !undone && state.undo.expanded.as_ref() == Some(&entry.id);
    RowView {
        id: entry.id.clone(),
        when: when_text(entry.time, state.now, &state.zone),
        target: where_text(name, entry),
        operation: entry.title.clone(),
        changes: if undone { page_text::UNDONE.to_owned() } else { changes_text(entry) },
        changes_tooltip: entry
            .undone
            .map(|time| page_text::undone_at(&when_text(time, state.now, &state.zone).tooltip)),
        size: (!undone).then(|| size_text(entry.size as f64)),
        undo: ButtonView {
            label: (if undoing { page_text::UNDOING } else { page_text::UNDO }).to_owned(),
            element: "undo.revert@table",
            enabled: !undone && !undoing,
            tooltip: Some(
                (if entry_engine(entry) == EngineName::Mongodb {
                    page_text::UNDO_DOCUMENTS
                } else {
                    page_text::UNDO_KEYS
                })
                .to_owned(),
            ),
        },
        remove: ButtonView {
            label: page_text::REMOVE.to_owned(),
            element: "undo.remove@table",
            enabled: true,
            tooltip: Some(page_text::REMOVE_TOOLTIP.to_owned()),
        },
        expand: (!undone).then_some("undo.details@table"),
        expanded,
        details: if expanded { state.undo.details.clone() } else { None },
    }
}

#[allow(clippy::cast_precision_loss)]
fn summary_of(state: &ShowState<'_>, shown: usize) -> Decided<TextView> {
    let settings = undo_settings(state.settings)?;
    let entries = &state.undo.entries;
    let used: f64 = entries.iter().map(|each| each.size as f64).sum();
    let total = page_text::summary(entries.len() as f64, &size_text(used), &size_text(settings.max_bytes));
    Ok(TextView {
        text: if js_trim(&state.undo.filter).is_empty() {
            total
        } else {
            format!("{} · {total}", page_text::shown(shown as f64))
        },
        tooltip: page_text::limits(
            settings.max_days,
            settings.max_entries,
            &size_text(settings.max_bytes),
            settings.max_documents_per_operation,
        ),
    })
}

/// Feature: undo.show.
///
/// # Errors
/// When a `datardo.undo` setting is not declared as Datardo is built with it, which a test rules out.
pub fn view(state: &ShowState<'_>) -> Decided<ShowView> {
    let undo = state.undo;
    let rows: Vec<RowView> = undo
        .entries
        .iter()
        .filter(|entry| matches_filter(entry, connection_name(state, entry), &undo.filter))
        .map(|entry| row_of(state, entry))
        .collect();
    let empty = if undo.entries.is_empty() {
        Some(page_text::EMPTY)
    } else if rows.is_empty() {
        Some(page_text::NO_MATCH)
    } else {
        None
    };
    let settings = undo_settings(state.settings)?;
    Ok(ShowView {
        title: page_text::TITLE.to_owned(),
        toolbar: ToolbarView {
            filter: FilterView { placeholder: page_text::FILTER.to_owned(), value: undo.filter.clone() },
            summary: summary_of(state, rows.len())?,
            undo_last: ButtonView {
                label: page_text::UNDO_LAST.to_owned(),
                element: "undo.last@toolbar",
                enabled: undo.entries.iter().any(|each| each.undone.is_none()),
                tooltip: None,
            },
            settings: SettingsButton {
                label: page_text::SETTINGS.to_owned(),
                feature: "settings.page",
                args: json!({ "group": "Undo history" }),
            },
            clear: ButtonView {
                label: page_text::CLEAR.to_owned(),
                element: "undo.clear@toolbar",
                enabled: !undo.entries.is_empty(),
                tooltip: None,
            },
        },
        notice: (!settings.enabled).then(|| page_text::OFF.to_owned()),
        message: undo.message.clone(),
        columns: page_text::COLUMNS.to_vec(),
        empty: empty.map(str::to_owned),
        rows,
    })
}

/// Feature: undo.show. Opening the page: no step; what follows shows the one **Undo history** tab of the app.
///
/// # Errors
/// Never.
pub fn plan(_context: &Context, _answers: &Answers) -> Decided<Outcome> {
    Ok(run(Plan {
        title: page_text::TITLE.to_owned(),
        steps: vec![],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: page_text::OPENS_NOTHING.to_owned() },
        publishes: false,
        after: vec![After::Open { page: "undo".to_owned(), at: None }],
    }))
}

/// Feature: undo.show, the opening of the page.
pub const OPEN: OperationFeature = OperationFeature { id: "undo.show", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::task::testing::{ROME, at};
    use crate::undo::state::history::{UndoEvent, reduce_undo};
    use crate::undo::testing::{app_state_with, assert_json, assert_match, cache, entry, key_entry, local, undo_with};
    use crate::undo::types::MEGABYTE;
    use datardo_shared::js::math_round;

    fn now() -> f64 {
        at(&[2026, 11, 19, 15])
    }

    fn page(undo: &UndoState) -> ShowView {
        let settings = app_state_with(undo_with(vec![]), &[]).settings;
        let connections = [local(), cache()];
        view(&ShowState { undo, connections: &connections, settings: &settings, now: now(), zone: ROME }).unwrap()
    }

    fn filtered(entries: Vec<UndoEntry>, filter: &str) -> UndoState {
        UndoState { filter: filter.to_owned(), ..undo_with(entries) }
    }

    fn twelve() -> Vec<UndoEntry> {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let size = math_round((3.4 * MEGABYTE) / 12.0) as u64;
        (0..12)
            .map(|index| {
                if index == 0 {
                    key_entry(&json!({ "id": "op-0", "size": size }))
                } else {
                    entry(&json!({
                        "id": format!("op-{index}"),
                        "size": size,
                        "title": if index == 1 { "Delete many in shop.orders" } else { "Edit" },
                    }))
                }
            })
            .collect()
    }

    mod undo_show {
        use super::*;

        #[test]
        fn summarizes_the_operations_and_their_space_with_the_shown_ones_when_filtered_and_the_limits_in_its_tooltip() {
            let shown = page(&undo_with(twelve()));
            assert_eq!(shown.toolbar.summary.text, "12 operations · 3.4 MB of 100 MB");
            assert_eq!(
                shown.toolbar.summary.tooltip,
                "Kept for 7 days, up to 200 operations and 100 MB; operations of more than 10,000 documents or keys aren't recorded."
            );
            let filtered = page(&filtered(twelve(), "db0"));
            assert_eq!(filtered.toolbar.summary.text, "1 shown · 12 operations · 3.4 MB of 100 MB");
        }

        #[test]
        fn opens_the_settings_page_at_the_settings_of_the_undo_history() {
            assert_match(&page(&undo_with(vec![])).toolbar.settings, &json!({ "feature": "settings.page" }));
        }

        #[test]
        fn shows_the_time_of_today_yesterday_and_older_operations_with_the_whole_date_in_the_tooltip() {
            assert_json(
                &when_text(at(&[2026, 11, 19, 14, 5, 9]), now(), &ROME),
                &json!({ "text": "14:05:09", "tooltip": "2026-11-19 14:05:09" }),
            );
            assert_eq!(when_text(at(&[2026, 11, 18, 14, 5, 9]), now(), &ROME).text, "yesterday 14:05");
            assert_eq!(when_text(at(&[2026, 10, 8, 14, 5, 9]), now(), &ROME).text, "10-08 14:05");
        }

        #[test]
        fn shows_the_target_with_the_connection_and_the_changes_without_the_zeros() {
            let rows = page(&undo_with(vec![entry(&json!({})), key_entry(&json!({}))])).rows;
            let targets: Vec<&str> = rows.iter().map(|row| row.target.as_str()).collect();
            assert_eq!(targets, ["Local › shop.orders", "Cache local › db0"]);
            assert_eq!(
                changes_text(&entry(&json!({ "inserted": 1, "updated": 2, "deleted": 3 }))),
                "1 inserted, 2 updated, 3 deleted"
            );
            assert_eq!(
                changes_text(&key_entry(&json!({ "inserted": 1, "updated": 2, "deleted": 3 }))),
                "1 created, 2 changed, 3 deleted"
            );
            assert_eq!(changes_text(&entry(&json!({ "inserted": 0, "updated": 2, "deleted": 0 }))), "2 updated");
        }

        #[test]
        fn filters_by_the_connection_the_target_without_the_connection_and_the_title_ignoring_case_and_keeps_the_filter()
         {
            let entries = vec![
                entry(&json!({})),
                key_entry(&json!({})),
                entry(&json!({ "id": "op-9", "title": "Import people.csv", "collection": "people" })),
            ];
            let ids = |filter: &str| -> Vec<String> {
                page(&filtered(entries.clone(), filter)).rows.iter().map(|row| row.id.as_str().to_owned()).collect()
            };
            assert_eq!(ids("cache"), ["op-k"]);
            assert_eq!(ids("SHOP.ORDERS"), ["op-1"]);
            assert_eq!(ids("db0"), ["op-k"]);
            assert_eq!(ids("import"), ["op-9"]);
            let kept = reduce_undo(undo_with(entries), &UndoEvent::Filtered { filter: "cache".into() });
            assert_eq!(kept.filter, "cache");
        }

        #[test]
        fn has_undo_and_on_each_row_and_undoing_disabled_while_its_undo_runs() {
            let undo = UndoState {
                undoing: vec![OperationId::from("op-1")],
                ..undo_with(vec![entry(&json!({})), key_entry(&json!({}))])
            };
            let rows = page(&undo).rows;
            assert_json(
                &rows[0].undo,
                &json!({
                    "label": "Undoing…",
                    "element": "undo.revert@table",
                    "enabled": false,
                    "tooltip": "Put the documents back as they were before this operation",
                }),
            );
            assert_match(
                &rows[1].undo,
                &json!({
                    "label": "Undo",
                    "enabled": true,
                    "tooltip": "Put the keys back as they were before this operation",
                }),
            );
            assert_match(&rows[1].remove, &json!({ "label": "✕", "element": "undo.remove@table" }));
        }

        #[test]
        fn shows_an_undone_operation_as_undone_with_when_in_its_tooltip_no_size_and_no_details() {
            let undo = UndoState {
                expanded: Some(OperationId::from("op-1")),
                ..undo_with(vec![entry(&json!({ "undone": at(&[2026, 11, 19, 14, 30]), "size": 0 }))])
            };
            let row = &page(&undo).rows[0];
            assert_match(
                row,
                &json!({ "changes": "undone", "changesTooltip": "Undone 2026-11-19 14:30:00", "expanded": false }),
            );
            assert_eq!(row.size, None);
            assert_eq!(row.expand, None);
        }

        #[test]
        fn expands_a_row_that_is_not_undone_with_what_undoing_does() {
            let rows = page(&undo_with(vec![entry(&json!({}))])).rows;
            assert_eq!(rows[0].expand, Some("undo.details@table"));
            let opened = reduce_undo(
                undo_with(vec![entry(&json!({}))]),
                &UndoEvent::Expanded { operation: Some(OperationId::from("op-1")) },
            );
            assert!(page(&opened).rows[0].expanded);
        }

        #[test]
        fn says_there_is_no_operation_yet_or_none_matching_the_filter() {
            assert_eq!(
                page(&undo_with(vec![])).empty.as_deref(),
                Some("No operations yet: changes made from Datardo to documents and keys show up here, to undo them.")
            );
            assert_eq!(
                page(&filtered(vec![entry(&json!({}))], "nothing like it")).empty.as_deref(),
                Some("No operations match the filter.")
            );
        }
    }
}
