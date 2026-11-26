//! Ported from `src/features/monitor/parts/choices.ts`
//! The choices of the Monitor page that are kept with its tab and restored with it (`monitor.show`, "Refreshing"):
//! **Auto**, the toolbar of the Operations section (the filter, **Running ≥**, **Idle connections**, **System
//! operations**), that of the Slow queries section (**Source**, **Database**, **Since**, **By query** or **All**, the
//! filter, the sort of the groups), the database chosen in the Stats section and the sorts of its two tables, the
//! filter, **Operation** and **Last** of the oplog, and the filter and sort of the sharded collections with the filter
//! and **Show** of the recent events. A tab keeps them as text by name, as every tab keeps its memory.

use super::intervals::{
    AUTO_INTERVALS, AutoInterval, DEFAULT_AUTO, FIRST_SINCE, Grouping, SINCE_CHOICES, SinceMinutes,
};
use super::slow_query_rows::GroupColumn;
use super::tiles::TableSort;
use crate::monitor::read_oplog::{OPLOG_OPERATIONS, OplogOperation};
use crate::monitor::read_sharding_events::EventScope;
use crate::monitor::types::SlowQuerySource;
use datardo_shared::js::{js_number_text, string_to_number};
use datardo_shared::json::{Json, JsonObject, serialize_js_number};
use serde::{Deserialize, Serialize};

/// A column of a table whose sort a tab keeps, by the name it is kept as.
pub trait TableColumn: Copy + PartialEq + Sized + 'static {
    /// The columns, in the order of the table.
    fn columns() -> &'static [Self];
    /// The column as the tab keeps it: `indexSize`.
    fn name(self) -> &'static str;
}

impl TableColumn for GroupColumn {
    fn columns() -> &'static [Self] {
        &Self::ALL
    }
    fn name(self) -> &'static str {
        self.as_str()
    }
}

/// The columns of **Databases** of the Stats section.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(missing_docs)]
pub enum DatabaseColumn {
    Name,
    Collections,
    Views,
    Documents,
    Data,
    Storage,
    Indexes,
    IndexSize,
}

impl TableColumn for DatabaseColumn {
    fn columns() -> &'static [Self] {
        &[
            Self::Name,
            Self::Collections,
            Self::Views,
            Self::Documents,
            Self::Data,
            Self::Storage,
            Self::Indexes,
            Self::IndexSize,
        ]
    }
    fn name(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Collections => "collections",
            Self::Views => "views",
            Self::Documents => "documents",
            Self::Data => "data",
            Self::Storage => "storage",
            Self::Indexes => "indexes",
            Self::IndexSize => "indexSize",
        }
    }
}

/// The columns of **Collections of …** of the Stats section.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(missing_docs)]
pub enum StatsCollectionColumn {
    Name,
    Type,
    Documents,
    AverageSize,
    Data,
    Storage,
    Indexes,
    IndexSize,
}

impl TableColumn for StatsCollectionColumn {
    fn columns() -> &'static [Self] {
        &[
            Self::Name,
            Self::Type,
            Self::Documents,
            Self::AverageSize,
            Self::Data,
            Self::Storage,
            Self::Indexes,
            Self::IndexSize,
        ]
    }
    fn name(self) -> &'static str {
        match self {
            Self::Name => "name",
            Self::Type => "type",
            Self::Documents => "documents",
            Self::AverageSize => "averageSize",
            Self::Data => "data",
            Self::Storage => "storage",
            Self::Indexes => "indexes",
            Self::IndexSize => "indexSize",
        }
    }
}

/// The columns of **Sharded collections**.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(missing_docs)]
pub enum ShardedColumn {
    Namespace,
    Key,
    Unique,
    Balancing,
    Chunks,
    ChunksPerShard,
    Data,
    Documents,
    Distribution,
    Balance,
    Jumbo,
}

impl TableColumn for ShardedColumn {
    fn columns() -> &'static [Self] {
        &[
            Self::Namespace,
            Self::Key,
            Self::Unique,
            Self::Balancing,
            Self::Chunks,
            Self::ChunksPerShard,
            Self::Data,
            Self::Documents,
            Self::Distribution,
            Self::Balance,
            Self::Jumbo,
        ]
    }
    fn name(self) -> &'static str {
        match self {
            Self::Namespace => "namespace",
            Self::Key => "key",
            Self::Unique => "unique",
            Self::Balancing => "balancing",
            Self::Chunks => "chunks",
            Self::ChunksPerShard => "chunksPerShard",
            Self::Data => "data",
            Self::Documents => "documents",
            Self::Distribution => "distribution",
            Self::Balance => "balance",
            Self::Jumbo => "jumbo",
        }
    }
}

/// A choice of **Last**: one of [`OPLOG_LAST_CHOICES`].
pub type OplogLast = u64;

/// The choices of **Last** of the oplog.
pub const OPLOG_LAST_CHOICES: [OplogLast; 3] = [50, 200, 1000];

/// The choices of **Operation** of the oplog, in the order of the list.
pub const OPLOG_OPERATION_CHOICES: [OplogOperation; 7] = OPLOG_OPERATIONS;

/// What a Monitor page tab keeps of its controls.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorChoices {
    /// **Auto**.
    pub auto: AutoInterval,
    /// The filter of the Operations section.
    pub operations_filter: String,
    /// **Running ≥**, in seconds.
    #[serde(serialize_with = "serialize_js_number")]
    pub running_at_least: f64,
    /// **Idle connections**.
    pub idle: bool,
    /// **System operations**.
    pub system: bool,
    /// **Source**.
    pub source: SlowQuerySource,
    /// The database of **Database**; absent before one is chosen, and for **All databases** of the server log.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
    /// **Since**.
    pub since: SinceMinutes,
    /// **By query** or **All**.
    pub grouping: Grouping,
    /// The filter of the Slow queries section.
    pub slow_filter: String,
    /// The sort of the groups, after a click on a header; absent, the largest total first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort: Option<TableSort<GroupColumn>>,
    /// The database chosen in the Stats section, whose collections are shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stats_database: Option<String>,
    /// The sort of **Databases**.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database_sort: Option<TableSort<DatabaseColumn>>,
    /// The sort of **Collections of …**.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection_sort: Option<TableSort<StatsCollectionColumn>>,
    /// The filter of the oplog.
    pub oplog_text: String,
    /// **Operation** of the oplog.
    pub oplog_operation: OplogOperation,
    /// **Last** of the oplog.
    pub oplog_last: OplogLast,
    /// The filter of **Sharded collections**.
    pub sharded_filter: String,
    /// The sort of **Sharded collections**.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sharded_sort: Option<TableSort<ShardedColumn>>,
    /// The filter of the recent events.
    pub events_text: String,
    /// **Show** of the recent events.
    pub events_scope: EventScope,
}

/// The choices of a page never shown: **Auto** at 5 s, nothing filtered, the profiler, the last hour, by query, the
/// oplog's entries but no-ops, the last 50, and the migrations, splits and balancer rounds of the events.
#[must_use]
pub fn initial_monitor_choices() -> MonitorChoices {
    MonitorChoices {
        auto: DEFAULT_AUTO,
        operations_filter: String::new(),
        running_at_least: 0.0,
        idle: false,
        system: false,
        source: SlowQuerySource::Profiler,
        database: None,
        since: FIRST_SINCE,
        grouping: Grouping::ByQuery,
        slow_filter: String::new(),
        sort: None,
        stats_database: None,
        database_sort: None,
        collection_sort: None,
        oplog_text: String::new(),
        oplog_operation: OplogOperation::AllButNoops,
        oplog_last: 50,
        sharded_filter: String::new(),
        sharded_sort: None,
        events_text: String::new(),
        events_scope: EventScope::Balancer,
    }
}

fn sort_of_text<Column: TableColumn>(kept: Option<&str>) -> Option<TableSort<Column>> {
    let mut parts = kept.unwrap_or_default().split(' ');
    let column = parts.next().unwrap_or_default();
    let direction = parts.next();
    let known = Column::columns().iter().copied().find(|each| each.name() == column)?;
    Some(TableSort { column: known, descending: direction != Some("ascending") })
}

fn sort_text<Column: TableColumn>(sort: Option<&TableSort<Column>>) -> String {
    sort.map_or_else(String::new, |sort| {
        format!("{} {}", sort.column.name(), if sort.descending { "descending" } else { "ascending" })
    })
}

fn seconds_of(kept: Option<&str>) -> f64 {
    let Some(kept) = kept.filter(|kept| !kept.is_empty()) else {
        return 0.0;
    };
    let seconds = string_to_number(kept);
    if !seconds.is_finite() || seconds < 0.0 { 0.0 } else { seconds }
}

fn source_text(source: SlowQuerySource) -> &'static str {
    match source {
        SlowQuerySource::Profiler => "profiler",
        SlowQuerySource::Log => "log",
    }
}

fn grouping_text(grouping: Grouping) -> &'static str {
    match grouping {
        Grouping::ByQuery => "by-query",
        Grouping::All => "all",
    }
}

fn scope_text(scope: EventScope) -> &'static str {
    match scope {
        EventScope::Balancer => "balancer",
        EventScope::Every => "every",
    }
}

fn non_empty(text: Option<&str>) -> Option<String> {
    text.filter(|text| !text.is_empty()).map(str::to_owned)
}

/// The choices kept with a tab, each one that is missing or not valid as it starts.
#[must_use]
pub fn monitor_choices_of(kept: Option<&JsonObject>) -> MonitorChoices {
    let text_of = |name: &str| kept.and_then(|kept| kept.get(name)).and_then(Json::as_str);
    let owned = |name: &str| text_of(name).unwrap_or_default().to_owned();
    let initial = initial_monitor_choices();
    let auto = AUTO_INTERVALS.iter().copied().find(|each| Some(each.to_string().as_str()) == text_of("auto"));
    let since = SINCE_CHOICES.iter().copied().find(|each| Some(each.to_string().as_str()) == text_of("since"));
    let operation =
        OPLOG_OPERATION_CHOICES.iter().copied().find(|each| Some(each.as_str()) == text_of("oplogOperation"));
    let last = OPLOG_LAST_CHOICES.iter().copied().find(|each| Some(each.to_string().as_str()) == text_of("oplogLast"));
    MonitorChoices {
        auto: auto.unwrap_or(initial.auto),
        operations_filter: owned("operationsFilter"),
        running_at_least: seconds_of(text_of("runningAtLeast")),
        idle: text_of("idle") == Some("true"),
        system: text_of("system") == Some("true"),
        source: if text_of("source") == Some("log") { SlowQuerySource::Log } else { SlowQuerySource::Profiler },
        database: non_empty(text_of("database")),
        since: since.unwrap_or(initial.since),
        grouping: if text_of("grouping") == Some("all") { Grouping::All } else { Grouping::ByQuery },
        slow_filter: owned("slowFilter"),
        sort: sort_of_text(text_of("sort")),
        stats_database: non_empty(text_of("statsDatabase")),
        database_sort: sort_of_text(text_of("databaseSort")),
        collection_sort: sort_of_text(text_of("collectionSort")),
        oplog_text: owned("oplogText"),
        oplog_operation: operation.unwrap_or(initial.oplog_operation),
        oplog_last: last.unwrap_or(initial.oplog_last),
        sharded_filter: owned("shardedFilter"),
        sharded_sort: sort_of_text(text_of("shardedSort")),
        events_text: owned("eventsText"),
        events_scope: if text_of("eventsScope") == Some("every") { EventScope::Every } else { EventScope::Balancer },
    }
}

/// The choices as the tab keeps them: text by name, in the order the tab keeps them.
#[must_use]
pub fn monitor_choices_record(choices: &MonitorChoices) -> JsonObject {
    let entries: [(&str, String); 21] = [
        ("auto", choices.auto.to_string()),
        ("operationsFilter", choices.operations_filter.clone()),
        ("runningAtLeast", js_number_text(choices.running_at_least)),
        ("idle", choices.idle.to_string()),
        ("system", choices.system.to_string()),
        ("source", source_text(choices.source).to_owned()),
        ("database", choices.database.clone().unwrap_or_default()),
        ("since", choices.since.to_string()),
        ("grouping", grouping_text(choices.grouping).to_owned()),
        ("slowFilter", choices.slow_filter.clone()),
        ("sort", sort_text(choices.sort.as_ref())),
        ("statsDatabase", choices.stats_database.clone().unwrap_or_default()),
        ("databaseSort", sort_text(choices.database_sort.as_ref())),
        ("collectionSort", sort_text(choices.collection_sort.as_ref())),
        ("oplogText", choices.oplog_text.clone()),
        ("oplogOperation", choices.oplog_operation.as_str().to_owned()),
        ("oplogLast", choices.oplog_last.to_string()),
        ("shardedFilter", choices.sharded_filter.clone()),
        ("shardedSort", sort_text(choices.sharded_sort.as_ref())),
        ("eventsText", choices.events_text.clone()),
        ("eventsScope", scope_text(choices.events_scope).to_owned()),
    ];
    entries.into_iter().map(|(name, value)| (name.to_owned(), Json::String(value))).collect()
}

/// The choices asked to be kept with the tab: `args.choices`, made valid; `None` when none were asked.
#[must_use]
pub fn monitor_choices_asked(args: &Json) -> Option<JsonObject> {
    match args.as_object()?.get("choices")? {
        Json::Object(asked) => Some(monitor_choices_record(&monitor_choices_of(Some(asked)))),
        // An array is an object to JavaScript, with none of the names: every choice as it starts.
        Json::Array(_) => Some(monitor_choices_record(&monitor_choices_of(None))),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    //! The tests of `test/unit/monitor/page-choices.test.ts` whose subject is the choices; what they check of the plan
    //! of `monitor.show` (not ported yet) is left out.

    mod monitor_show {
        use super::super::*;
        use crate::connection::testing::{assert_match, merged};
        use serde_json::json;

        fn object(value: Json) -> JsonObject {
            match value {
                Json::Object(object) => object,
                _ => JsonObject::new(),
            }
        }

        #[test]
        fn keeps_auto_the_filters_the_choices_of_the_toolbars_and_the_sort_with_the_tab_and_restores_them() {
            let choices = MonitorChoices {
                auto: 15,
                operations_filter: "orders".to_owned(),
                running_at_least: 5.0,
                idle: true,
                source: SlowQuerySource::Log,
                since: 1440,
                grouping: Grouping::All,
                slow_filter: "{ status: ? }".to_owned(),
                sort: Some(TableSort { column: GroupColumn::Average, descending: false }),
                ..initial_monitor_choices()
            };
            let kept = monitor_choices_record(&choices);
            assert_match(&kept, &json!({ "auto": "15", "idle": "true", "sort": "average ascending", "database": "" }));
            assert_eq!(monitor_choices_of(Some(&kept)), choices);
        }

        #[test]
        fn keeps_the_database_the_sorts_the_oplog_filter_and_the_events_filter_of_stats_replication_and_sharding() {
            let choices = MonitorChoices {
                stats_database: Some("shop".to_owned()),
                database_sort: Some(TableSort { column: DatabaseColumn::Storage, descending: true }),
                collection_sort: Some(TableSort { column: StatsCollectionColumn::Name, descending: false }),
                oplog_text: "shop.orders".to_owned(),
                oplog_operation: OplogOperation::Update,
                oplog_last: 200,
                sharded_filter: "customerId".to_owned(),
                sharded_sort: Some(TableSort { column: ShardedColumn::Chunks, descending: true }),
                events_text: "moveChunk".to_owned(),
                events_scope: EventScope::Every,
                ..initial_monitor_choices()
            };
            let kept = monitor_choices_record(&choices);
            assert_match(
                &kept,
                &json!({ "databaseSort": "storage descending", "oplogLast": "200", "eventsScope": "every" }),
            );
            assert_eq!(monitor_choices_of(Some(&kept)), choices);
            let changed = object(merged(
                Json::Object(kept),
                &json!({ "oplogLast": "7", "eventsScope": "some", "shardedSort": "nothing up" }),
            ));
            assert_eq!(
                monitor_choices_of(Some(&changed)),
                MonitorChoices { oplog_last: 50, events_scope: EventScope::Balancer, sharded_sort: None, ..choices }
            );
        }

        #[test]
        fn starts_a_tab_that_kept_nothing_or_something_not_valid_with_auto_at_5_s_the_profiler_the_last_hour_by_query()
        {
            assert_eq!(monitor_choices_of(None), initial_monitor_choices());
            let invalid = object(json!({ "auto": "7", "since": "soon", "runningAtLeast": "-3", "sort": "nothing up" }));
            assert_eq!(monitor_choices_of(Some(&invalid)), initial_monitor_choices());
            assert_eq!(monitor_choices_asked(&json!({ "section": "operations" })), None);
        }
    }
}
