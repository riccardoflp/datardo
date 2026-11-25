//! Ported from `src/features/task/file-names.ts`
//! Feature: task.file-names — the name of the file or folder each run writes, from the task's file name pattern, and
//! which patterns are accepted.

use super::local_time::LocalZone;
use super::next_runs::two_digits;
use super::text::{file_name_text, schedule_text};
use datardo_shared::state::tasks::{ScheduledTask, TaskFormat, TaskKind};
use datardo_shared::text_units::{is_js_space, js_trim};

/// The pattern of a new task.
pub const DEFAULT_PATTERN: &str = "{name}_{date}_{time}";

const PLACEHOLDERS: [&str; 13] =
    ["name", "connection", "database", "collection", "date", "time", "YYYY", "MM", "DD", "HH", "mm", "ss", "weekday"];

/// The placeholders that change from one run to another: a pattern needs one of them.
const TIME_PLACEHOLDERS: [&str; 9] =
    ["{date}", "{time}", "{YYYY}", "{MM}", "{DD}", "{HH}", "{mm}", "{ss}", "{weekday}"];

/// What the source of a task is called in its names.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PatternValues {
    /// The collection, else the database, else the connection's name.
    pub name: String,
    /// The connection's name.
    pub connection: String,
    /// The database, empty for every database.
    pub database: String,
    /// The collection, empty for every collection.
    pub collection: String,
}

/// What names the output of a run: the pattern, the format and the source of a task (or of the form of one).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct OutputSource<'a> {
    /// The file name pattern.
    pub pattern: &'a str,
    /// The format.
    pub format: TaskFormat,
    /// The database, when one.
    pub database: Option<&'a str>,
    /// The collection, when one.
    pub collection: Option<&'a str>,
}

impl<'a> OutputSource<'a> {
    /// The source of a task.
    #[must_use]
    pub fn of(task: &'a ScheduledTask) -> Self {
        Self {
            pattern: &task.pattern,
            format: task.format,
            database: task.database.as_deref(),
            collection: task.collection.as_deref(),
        }
    }
}

/// The `{…}` of a pattern in order, as `/\{([^}]*)\}/gu` finds them: where each starts and ends, and what is inside.
fn braces(pattern: &str) -> Vec<(usize, usize, &str)> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(open) = pattern.get(from..).and_then(|rest| rest.find('{')).map(|at| from + at) {
        let Some(close) = pattern.get(open..).and_then(|rest| rest.find('}')).map(|at| open + at) else {
            break;
        };
        found.push((open, close + 1, pattern.get(open + 1..close).unwrap_or_default()));
        from = close + 1;
    }
    found
}

/// Why a pattern cannot be used, or none when it can.
#[must_use]
pub fn pattern_error(pattern: &str) -> Option<String> {
    if js_trim(pattern).is_empty() {
        return Some(file_name_text::EMPTY.to_owned());
    }
    if pattern.contains(['\\', '/']) {
        return Some(file_name_text::SEPARATOR.to_owned());
    }
    if let Some((_, _, unknown)) = braces(pattern).into_iter().find(|(_, _, inside)| !PLACEHOLDERS.contains(inside)) {
        return Some(file_name_text::unknown(unknown));
    }
    if TIME_PLACEHOLDERS.iter().any(|placeholder| pattern.contains(placeholder)) {
        None
    } else {
        Some(file_name_text::NO_DATE.to_owned())
    }
}

/// A name any system accepts as a file name: every run of `\ / : * ? " < > |` and white space becomes `_`, leading and
/// trailing `.` and `_` are removed, and an empty name is `output`.
#[must_use]
pub fn safe_file_name(name: &str) -> String {
    let mut replaced = String::with_capacity(name.len());
    let mut in_run = false;
    for character in name.chars() {
        if matches!(character, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || is_js_space(character) {
            if !in_run {
                replaced.push('_');
            }
            in_run = true;
        } else {
            replaced.push(character);
            in_run = false;
        }
    }
    let safe = replaced.trim_matches(['.', '_']);
    if safe.is_empty() { file_name_text::FALLBACK.to_owned() } else { safe.to_owned() }
}

/// The values of the placeholders at a moment, in local time.
fn time_values(date: f64, zone: &LocalZone) -> [(&'static str, String); 9] {
    let at = zone.fields(date);
    let field = |value: Option<i64>| value.map_or_else(|| "NaN".to_owned(), two_digits);
    let year = at.map_or_else(|| "NaN".to_owned(), |at| at.year.to_string());
    let month = field(at.map(|at| at.month + 1));
    let day = field(at.map(|at| at.date));
    let hours = field(at.map(|at| at.hours));
    let minutes = field(at.map(|at| at.minutes));
    let seconds = field(at.map(|at| at.seconds));
    let weekday = at.and_then(|at| schedule_text::WEEKDAY_NAMES.get(usize::from(at.weekday))).copied();
    [
        ("date", format!("{year}-{month}-{day}")),
        ("time", format!("{hours}-{minutes}-{seconds}")),
        ("YYYY", year),
        ("MM", month),
        ("DD", day),
        ("HH", hours),
        ("mm", minutes),
        ("ss", seconds),
        ("weekday", weekday.unwrap_or_default().to_owned()),
    ]
}

/// The name of a run at `date` (milliseconds since 1970, shown in local time), without its extension.
#[must_use]
pub fn expand_pattern(pattern: &str, date: f64, values: &PatternValues, zone: &LocalZone) -> String {
    let times = time_values(date, zone);
    let value = |key: &str| -> Option<&str> {
        match key {
            "name" => Some(&values.name),
            "connection" => Some(&values.connection),
            "database" => Some(&values.database),
            "collection" => Some(&values.collection),
            _ => times.iter().find(|(name, _)| *name == key).map(|(_, value)| value.as_str()),
        }
    };
    let mut name = String::with_capacity(pattern.len());
    let mut from = 0;
    for (open, close, key) in braces(pattern) {
        name.push_str(pattern.get(from..open).unwrap_or_default());
        name.push_str(value(key).unwrap_or_else(|| pattern.get(open..close).unwrap_or_default()));
        from = close;
    }
    name.push_str(pattern.get(from..).unwrap_or_default());
    safe_file_name(&name)
}

/// What a task's source is called: as **Back up…** and **Export collection…** name their files.
#[must_use]
pub fn pattern_values(database: Option<&str>, collection: Option<&str>, connection_name: &str) -> PatternValues {
    PatternValues {
        name: collection.or(database).unwrap_or(connection_name).to_owned(),
        connection: connection_name.to_owned(),
        database: database.unwrap_or_default().to_owned(),
        collection: collection.unwrap_or_default().to_owned(),
    }
}

/// Whether a task's format writes a folder rather than a file.
#[must_use]
pub fn writes_folder(kind: TaskKind, format: TaskFormat) -> bool {
    kind == TaskKind::Backup && format != TaskFormat::Archive
}

/// The extension of what a run writes: `.agz` for an archive, none for a folder backup, that of an export.
#[must_use]
pub fn output_extension(format: TaskFormat) -> &'static str {
    match format {
        TaskFormat::Archive => ".agz",
        TaskFormat::Gzip | TaskFormat::Plain => "",
        TaskFormat::Json => ".json",
        TaskFormat::Jsonl => ".jsonl",
        TaskFormat::Csv => ".csv",
    }
}

/// Feature: task.file-names — the name, with its extension, of what a run of the task writes when it starts at `date`
/// (milliseconds since 1970, in local time).
#[must_use]
pub fn output_name(source: &OutputSource<'_>, date: f64, connection_name: &str, zone: &LocalZone) -> String {
    let values = pattern_values(source.database, source.collection, connection_name);
    expand_pattern(source.pattern, date, &values, zone) + output_extension(source.format)
}

/// The name with `_2`, `_3`… added before the extension while `is_taken` says the name exists: `shop_…_2.agz`.
#[must_use]
pub fn free_name(name: &str, extension: &str, is_taken: impl Fn(&str) -> bool) -> String {
    let base = if extension.is_empty() { name } else { name.strip_suffix(extension).unwrap_or(name) };
    let mut candidate = name.to_owned();
    let mut number = 2_u64;
    while is_taken(&candidate) {
        candidate = format!("{base}_{number}{extension}");
        number += 1;
    }
    candidate
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::task::testing::{ROME, at, task};
    use datardo_shared::state::tasks::ScheduledTask;

    fn name(task: &ScheduledTask, date: f64, connection: &str) -> String {
        output_name(&OutputSource::of(task), date, connection, &ROME)
    }

    /// Thursday 8 October 2026, 16:45:12.
    fn thursday() -> f64 {
        at(&[2026, 10, 8, 16, 45, 12])
    }

    mod task_file_names {
        use super::*;

        #[test]
        fn names_the_outputs_of_the_default_pattern_by_the_database_the_collection_or_the_connection() {
            assert_eq!(name(&task(|_| {}), thursday(), "Local"), "shop_2026-10-08_16-45-12.agz");
            assert_eq!(
                name(&task(|task| task.format = TaskFormat::Gzip), thursday(), "Local"),
                "shop_2026-10-08_16-45-12"
            );
            let export = task(|task| {
                task.kind = TaskKind::Export;
                task.collection = Some("orders".to_owned());
                task.format = TaskFormat::Csv;
            });
            assert_eq!(name(&export, thursday(), "Local"), "orders_2026-10-08_16-45-12.csv");
            let no_database = task(|task| task.database = None);
            assert_eq!(name(&no_database, thursday(), "My Server"), "My_Server_2026-10-08_16-45-12.agz");
        }

        #[test]
        fn expands_every_placeholder_in_local_time() {
            let every = task(|task| {
                task.pattern = "{connection}-{database}.{collection}-{YYYY}{MM}{DD}-{HH}{mm}{ss}-{weekday}".to_owned();
                task.collection = Some("orders".to_owned());
                task.format = TaskFormat::Plain;
            });
            assert_eq!(name(&every, thursday(), "Prod DB"), "Prod_DB-shop.orders-20261008-164512-Thu");
        }

        #[test]
        fn leaves_an_empty_collection_empty_and_trims_what_is_left() {
            let pattern = task(|task| task.pattern = "{collection}{date}".to_owned());
            assert_eq!(name(&pattern, thursday(), "Local"), "2026-10-08.agz");
        }

        #[test]
        fn refuses_unknown_placeholders_separators_and_patterns_without_the_date_or_time() {
            assert_eq!(
                pattern_error("{day}").as_deref(),
                Some(
                    "Unknown placeholder {day}: use {name} {connection} {database} {collection} {date} {time} {YYYY} {MM} {DD} {HH} {mm} {ss} {weekday}"
                )
            );
            assert_eq!(
                pattern_error("backup").as_deref(),
                Some("Include the date or time, e.g. {date}_{time}, so the runs write different files")
            );
            assert_eq!(
                pattern_error("daily/{date}").as_deref(),
                Some("The file name cannot contain / or \\: choose the folder instead")
            );
            assert_eq!(pattern_error("   ").as_deref(), Some("Enter a file name"));
            assert_eq!(pattern_error("{name}_{date}_{time}"), None);
        }

        #[test]
        fn accepts_a_pattern_with_only_weekday_seven_names_one_per_day_of_the_week() {
            assert_eq!(pattern_error("{weekday}"), None);
            let weekly = task(|task| task.pattern = "{weekday}".to_owned());
            let names: Vec<String> = (0..7).map(|day| name(&weekly, at(&[2026, 11, 8 + day, 2]), "Local")).collect();
            assert_eq!(names, ["Sun.agz", "Mon.agz", "Tue.agz", "Wed.agz", "Thu.agz", "Fri.agz", "Sat.agz"]);
        }

        #[test]
        fn never_writes_a_character_windows_refuses_whatever_the_names() {
            let awkward = "a\\b/c:d*e?f\"g<h>i|j k\tl";
            let named = task(|task| {
                task.pattern = "{connection}{database}{collection}{date}".to_owned();
                task.database = Some(awkward.to_owned());
                task.collection = Some(format!(".{awkward}."));
            });
            let written = name(&named, thursday(), &format!(" {awkward} "));
            assert!(!written.chars().any(|character| "\\/:*?\"<>|".contains(character) || is_js_space(character)));
            assert!(!written.starts_with(['.', '_']));
            assert!(!written.ends_with("_.agz") && !written.ends_with("..agz"));
            let unknown = task(|task| {
                task.pattern = "{collection}".to_owned();
                task.database = Some("???".to_owned());
            });
            assert!(name(&unknown, thursday(), "x").len() > 4);
        }

        #[test]
        fn adds_a_number_before_the_extension_when_the_name_exists() {
            let taken = ["shop.agz", "shop_2.agz"];
            assert_eq!(free_name("shop.agz", ".agz", |name| taken.contains(&name)), "shop_3.agz");
            assert_eq!(free_name("shop-20261101", "", |name| name == "shop-20261101"), "shop-20261101_2");
        }
    }

    #[test]
    fn names_the_outputs_as_javascript_does_in_each_zone() {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/fixtures/task/local-time.json")).unwrap();
        let named = task(|task| {
            task.pattern = "{name}_{date}_{time}-{weekday}-{YYYY}{MM}{DD}{HH}{mm}{ss}".to_owned();
        });
        for zone in fixture["zones"].as_array().unwrap() {
            let rule = LocalZone::parse(zone["rule"].as_str().unwrap()).unwrap();
            for case in zone["names"].as_array().unwrap() {
                let written = output_name(&OutputSource::of(&named), case["time"].as_f64().unwrap(), "Local", &rule);
                assert_eq!(written, case["name"].as_str().unwrap(), "{}", zone["name"]);
            }
        }
    }
}
