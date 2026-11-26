//! Ported from `src/features/task/next-runs.ts`
//! Feature: task.next-runs — the times a schedule gives, in local time, also on the days daylight saving starts and
//! ends.
//!
//! Local time is the zone a feature is given ([`LocalZone`]), through the local fields of `Date` built from a given
//! time: no clock is read (R3.1). On the day daylight saving starts, a time that does not exist is the time the clock
//! reaches in the new time (02:30 is 03:30), as `Date` resolves it; on the day it ends, a time that happens twice is
//! its first.

use datardo_shared::zone::{DAY_MS, LocalFields, LocalZone};
use super::text::schedule_text;
use datardo_shared::state::tasks::{Schedule, Weekday};
use datardo_shared::js::js_trim;

/// The hours a schedule of every N hours may have.
pub const HOUR_CHOICES: [u32; 7] = [1, 2, 3, 4, 6, 8, 12];

/// How many days `next_run` and `previous_run` look through.
const DAYS_LOOKED: i64 = 10;

/// A time of the day.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TimeOfDay {
    /// The hours, 0 to 23.
    pub hours: u32,
    /// The minutes, 0 to 59.
    pub minutes: u32,
}

/// `HH:MM` (also `H:MM`) as a time of the day, or none when it is not one.
#[must_use]
pub fn parse_time(text: &str) -> Option<TimeOfDay> {
    let (hours, minutes) = js_trim(text).split_once(':')?;
    let digits = |part: &str, sizes: &[usize]| {
        (sizes.contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_digit()))
            .then(|| part.parse::<u32>().ok())
    };
    let hours = digits(hours, &[1, 2])??;
    let minutes = digits(minutes, &[2])??;
    (hours < 24 && minutes < 60).then_some(TimeOfDay { hours, minutes })
}

/// Two digits: `07`.
#[must_use]
pub fn two_digits(value: i64) -> String {
    format!("{value:02}")
}

/// `HH:MM`.
#[must_use]
pub fn clock_text(time: TimeOfDay) -> String {
    format!("{}:{}", two_digits(i64::from(time.hours)), two_digits(i64::from(time.minutes)))
}

/// The time of the day of a schedule.
fn time_of(schedule: &Schedule) -> &str {
    match schedule {
        Schedule::Hours { time, .. } | Schedule::Daily { time } | Schedule::Weekly { time, .. } => time,
    }
}

/// The times of the day a schedule runs at, in order: every N hours from `time`'s hour modulo N.
#[must_use]
pub fn times_of_day(schedule: &Schedule) -> Vec<TimeOfDay> {
    let Some(time) = parse_time(time_of(schedule)) else {
        return Vec::new();
    };
    let Schedule::Hours { every, .. } = schedule else {
        return vec![time];
    };
    let every = (*every).clamp(1, 24);
    (time.hours % every..24).step_by(every as usize).map(|hours| TimeOfDay { hours, minutes: time.minutes }).collect()
}

/// A local calendar day.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Day {
    year: i64,
    month: i64,
    date: i64,
}

/// The runs on one local day, in order, a time that two local times resolve to counted once.
fn runs_on_day(schedule: &Schedule, day: Day, zone: &LocalZone) -> Vec<f64> {
    let weekday = zone.time(day.year, day.month, day.date, 12, 0, 0).and_then(|noon| zone.fields(noon));
    if let Schedule::Weekly { days, .. } = schedule
        && !weekday.is_some_and(|noon| days.contains(&noon.weekday))
    {
        return Vec::new();
    }
    let mut times: Vec<f64> = times_of_day(schedule)
        .into_iter()
        .filter_map(|time| zone.time(day.year, day.month, day.date, i64::from(time.hours), i64::from(time.minutes), 0))
        .collect();
    times.sort_by(f64::total_cmp);
    times.dedup();
    times
}

/// The local days from the one of `from`, one at a time forward or backward.
fn days(from: f64, direction: i64, zone: &LocalZone) -> Vec<Day> {
    let Some(start) = zone.fields(from) else {
        return Vec::new();
    };
    (0..DAYS_LOOKED)
        .filter_map(|index| {
            // At noon, which no change of daylight saving moves to another day.
            let noon = zone.time(start.year, start.month, start.date + index * direction, 12, 0, 0)?;
            let day = zone.fields(noon)?;
            Some(Day { year: day.year, month: day.month, date: day.date })
        })
        .collect()
}

/// The first run strictly after `after` (milliseconds since 1970), looking from the day before for 10 days.
#[must_use]
pub fn next_run(schedule: &Schedule, after: f64, zone: &LocalZone) -> Option<f64> {
    #[allow(clippy::cast_precision_loss)]
    let from = after - DAY_MS as f64;
    days(from, 1, zone)
        .into_iter()
        .find_map(|day| runs_on_day(schedule, day, zone).into_iter().find(|time| *time > after))
}

/// The last run at or before `at`, looking back 10 days.
#[must_use]
pub fn previous_run(schedule: &Schedule, at: f64, zone: &LocalZone) -> Option<f64> {
    #[allow(clippy::cast_precision_loss)]
    let from = at + DAY_MS as f64;
    days(from, -1, zone)
        .into_iter()
        .find_map(|day| runs_on_day(schedule, day, zone).into_iter().rfind(|time| *time <= at))
}

/// The next `count` runs after `after`, each strictly after the one before.
#[must_use]
pub fn next_runs(schedule: &Schedule, after: f64, count: usize, zone: &LocalZone) -> Vec<f64> {
    let mut runs = Vec::new();
    let mut from = after;
    while runs.len() < count {
        let Some(next) = next_run(schedule, from, zone) else {
            break;
        };
        runs.push(next);
        from = next;
    }
    runs
}

/// The days of a weekly schedule in words, from Monday: `Mon, Thu`, `Weekdays`, `Every day`.
fn days_text(chosen: &[Weekday]) -> String {
    let ordered: Vec<Weekday> = [1, 2, 3, 4, 5, 6, 0].into_iter().filter(|day| chosen.contains(day)).collect();
    if ordered.len() == 7 {
        return schedule_text::EVERY_DAY.to_owned();
    }
    if ordered.len() == 5 && !ordered.contains(&0) && !ordered.contains(&6) {
        return schedule_text::WEEKDAYS.to_owned();
    }
    ordered
        .iter()
        .map(|day| schedule_text::WEEKDAY_NAMES.get(usize::from(*day)).copied().unwrap_or_default())
        .collect::<Vec<_>>()
        .join(", ")
}

/// A schedule in words: `Every 6 hours (02:30, 08:30, 14:30, 20:30)`, `Every hour at :30`, `Daily at 02:00`, `Mon,
/// Thu at 23:30`; `No days chosen`; `Invalid time`.
#[must_use]
pub fn describe_schedule(schedule: &Schedule) -> String {
    let times: Vec<String> = times_of_day(schedule).into_iter().map(clock_text).collect();
    let Some(first) = times.first() else {
        return schedule_text::INVALID_TIME.to_owned();
    };
    match schedule {
        Schedule::Daily { .. } => schedule_text::daily(first),
        Schedule::Weekly { days, .. } => {
            if days.iter().any(|day| *day <= 6) {
                schedule_text::weekly(&days_text(days), first)
            } else {
                schedule_text::NO_DAYS.to_owned()
            }
        }
        Schedule::Hours { every, .. } => {
            if *every == 1 {
                schedule_text::hourly(first.get(3..).unwrap_or_default())
            } else {
                schedule_text::every_hours(*every, &times.join(", "))
            }
        }
    }
}

fn same_day(first: Option<LocalFields>, second: Option<LocalFields>) -> bool {
    match (first, second) {
        (Some(first), Some(second)) => {
            first.year == second.year && first.month == second.month && first.date == second.date
        }
        _ => false,
    }
}

/// The local day `offset` days from the one of `now`, at noon.
fn day_from(now: f64, offset: i64, zone: &LocalZone) -> Option<LocalFields> {
    let today = zone.fields(now)?;
    zone.fields(zone.time(today.year, today.month, today.date + offset, 12, 0, 0)?)
}

/// `HH:MM` of local fields; `NaN:NaN` for an invalid date, as JavaScript writes it.
fn clock_of(fields: Option<LocalFields>) -> String {
    fields.map_or_else(
        || "NaN:NaN".to_owned(),
        |fields| format!("{}:{}", two_digits(fields.hours), two_digits(fields.minutes)),
    )
}

/// A time as the page says it, from `now`: `today 02:00`, `tomorrow 02:00`, `yesterday 23:30`, `Fri 13 Nov 02:00`.
#[must_use]
pub fn when_text(at: f64, now: f64, zone: &LocalZone) -> String {
    let date = zone.fields(at);
    let time = clock_of(date);
    if same_day(date, day_from(now, 0, zone)) {
        return schedule_text::today(&time);
    }
    if same_day(date, day_from(now, 1, zone)) {
        return schedule_text::tomorrow(&time);
    }
    if same_day(date, day_from(now, -1, zone)) {
        return schedule_text::yesterday(&time);
    }
    let Some(date) = date else {
        return format!(" NaN  {time}");
    };
    let weekday = schedule_text::WEEKDAY_NAMES.get(usize::from(date.weekday)).copied().unwrap_or_default();
    let month = usize::try_from(date.month).ok().and_then(|month| schedule_text::MONTH_NAMES.get(month));
    format!("{weekday} {} {} {time}", date.date, month.copied().unwrap_or_default())
}

/// The local time of the day of a moment, `HH:MM`.
#[must_use]
pub fn time_text(at: f64, zone: &LocalZone) -> String {
    clock_of(zone.fields(at))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::task::testing::{ROME, at, local};
    use serde_json::Value;

    fn daily_0230() -> Schedule {
        Schedule::Daily { time: "02:30".to_owned() }
    }

    fn locals(times: &[f64]) -> Vec<String> {
        times.iter().map(|time| local(Some(*time))).collect()
    }

    mod task_next_runs {
        use super::*;

        #[test]
        fn runs_a_daily_schedule_at_its_time_the_next_day_after_it_and_across_the_new_year() {
            assert_eq!(local(next_run(&daily_0230(), at(&[2026, 11, 11, 1]), &ROME)), "2026-11-11 02:30");
            assert_eq!(local(next_run(&daily_0230(), at(&[2026, 11, 11, 2, 30]), &ROME)), "2026-11-12 02:30");
            assert_eq!(local(next_run(&daily_0230(), at(&[2026, 12, 31, 23]), &ROME)), "2027-01-01 02:30");
        }

        #[test]
        fn runs_every_6_hours_at_08_15_from_02_15() {
            let schedule = Schedule::Hours { every: 6, time: "08:15".to_owned() };
            assert_eq!(
                locals(&next_runs(&schedule, at(&[2026, 11, 11]), 5, &ROME)),
                ["2026-11-11 02:15", "2026-11-11 08:15", "2026-11-11 14:15", "2026-11-11 20:15", "2026-11-12 02:15"]
            );
        }

        #[test]
        fn runs_weekly_on_mon_and_thu_at_23_30() {
            let schedule = Schedule::Weekly { days: vec![1, 4], time: "23:30".to_owned() };
            assert_eq!(
                locals(&next_runs(&schedule, at(&[2026, 11, 11, 12]), 3, &ROME)),
                ["2026-11-12 23:30", "2026-11-16 23:30", "2026-11-19 23:30"]
            );
        }

        #[test]
        fn runs_a_time_that_does_not_exist_when_daylight_saving_starts_in_the_new_time() {
            assert_eq!(
                locals(&next_runs(&daily_0230(), at(&[2026, 3, 27, 12]), 3, &ROME)),
                ["2026-03-28 02:30", "2026-03-29 03:30", "2026-03-30 02:30"]
            );
        }

        #[test]
        fn runs_a_time_that_happens_twice_when_daylight_saving_ends_once_25_hours_before_the_next() {
            let runs = next_runs(&daily_0230(), at(&[2026, 10, 24, 12]), 2, &ROME);
            assert_eq!(locals(&runs), ["2026-10-25 02:30", "2026-10-26 02:30"]);
            assert_eq!(runs[1] - runs[0], 25.0 * 3_600_000.0);
        }

        #[test]
        fn runs_every_hour_at_30_once_in_the_hour_that_daylight_saving_skips() {
            let schedule = Schedule::Hours { every: 1, time: "00:30".to_owned() };
            assert_eq!(
                locals(&next_runs(&schedule, at(&[2026, 3, 29, 0, 45]), 3, &ROME)),
                ["2026-03-29 01:30", "2026-03-29 03:30", "2026-03-29 04:30"]
            );
        }

        #[test]
        fn skips_no_day_and_runs_no_day_twice_across_the_start_of_daylight_saving() {
            let days: Vec<String> = locals(&next_runs(&daily_0230(), at(&[2026, 3, 25]), 9, &ROME))
                .into_iter()
                .map(|time| time.get(..10).unwrap_or_default().to_owned())
                .collect();
            assert_eq!(
                days,
                [
                    "2026-03-25",
                    "2026-03-26",
                    "2026-03-27",
                    "2026-03-28",
                    "2026-03-29",
                    "2026-03-30",
                    "2026-03-31",
                    "2026-04-01",
                    "2026-04-02",
                ]
            );
        }

        #[test]
        fn has_no_next_run_for_a_weekly_schedule_without_days_nor_for_a_time_that_does_not_parse() {
            let no_days = Schedule::Weekly { days: vec![], time: "07:00".to_owned() };
            assert_eq!(next_run(&no_days, at(&[2026, 11, 11]), &ROME), None);
            assert_eq!(next_run(&Schedule::Daily { time: "25:00".to_owned() }, at(&[2026, 11, 11]), &ROME), None);
            assert_eq!(next_run(&Schedule::Daily { time: "soon".to_owned() }, at(&[2026, 11, 11]), &ROME), None);
        }

        #[test]
        fn gives_as_the_previous_run_of_a_daily_schedule_the_run_at_the_very_time_asked() {
            assert_eq!(local(previous_run(&daily_0230(), at(&[2026, 11, 11, 2, 30, 0]), &ROME)), "2026-11-11 02:30");
            assert_eq!(local(previous_run(&daily_0230(), at(&[2026, 11, 11, 2, 29, 59]), &ROME)), "2026-11-10 02:30");
        }

        #[test]
        fn accepts_h_mm() {
            let schedule = Schedule::Daily { time: "7:05".to_owned() };
            assert_eq!(local(next_run(&schedule, at(&[2026, 11, 11]), &ROME)), "2026-11-11 07:05");
        }

        #[test]
        fn describes_schedules_in_words() {
            let weekly = |days: Vec<Weekday>| Schedule::Weekly { days, time: "07:00".to_owned() };
            assert_eq!(
                describe_schedule(&Schedule::Hours { every: 6, time: "02:30".to_owned() }),
                "Every 6 hours (02:30, 08:30, 14:30, 20:30)"
            );
            assert_eq!(describe_schedule(&Schedule::Hours { every: 1, time: "00:30".to_owned() }), "Every hour at :30");
            assert_eq!(describe_schedule(&Schedule::Daily { time: "02:00".to_owned() }), "Daily at 02:00");
            assert_eq!(
                describe_schedule(&Schedule::Weekly { days: vec![4, 1], time: "23:30".to_owned() }),
                "Mon, Thu at 23:30"
            );
            assert_eq!(describe_schedule(&weekly(vec![1, 2, 3, 4, 5])), "Weekdays at 07:00");
            assert_eq!(describe_schedule(&weekly(vec![0, 1, 2, 3, 4, 5, 6])), "Every day at 07:00");
            assert_eq!(describe_schedule(&weekly(vec![])), "No days chosen");
            assert_eq!(describe_schedule(&Schedule::Daily { time: "25:00".to_owned() }), "Invalid time");
        }
    }

    #[test]
    fn resolves_local_times_as_javascript_does_in_each_zone() {
        let fixture: Value = serde_json::from_str(include_str!("../../tests/fixtures/task/local-time.json")).unwrap();
        let number = |value: &Value| value.as_i64().unwrap_or_default();
        for zone in fixture["zones"].as_array().unwrap() {
            let rule = LocalZone::parse(zone["rule"].as_str().unwrap()).unwrap();
            for case in zone["made"].as_array().unwrap() {
                let parts: Vec<i64> = case["parts"].as_array().unwrap().iter().map(number).collect();
                let made = rule.time(parts[0], parts[1], parts[2], parts[3], parts[4], parts[5]);
                assert_eq!(made, case["time"].as_f64(), "{} {:?}", zone["name"], parts);
            }
            for case in zone["fields"].as_array().unwrap() {
                let fields = rule.fields(case["time"].as_f64().unwrap()).unwrap();
                let expected: Vec<i64> = case["fields"].as_array().unwrap().iter().map(number).collect();
                let got = vec![
                    fields.year,
                    fields.month,
                    fields.date,
                    fields.hours,
                    fields.minutes,
                    fields.seconds,
                    i64::from(fields.weekday),
                ];
                assert_eq!(got, expected, "{} {}", zone["name"], case["time"]);
            }
        }
    }

    #[test]
    fn gives_the_runs_and_their_texts_as_javascript_does_in_each_zone() {
        let fixture: Value = serde_json::from_str(include_str!("../../tests/fixtures/task/local-time.json")).unwrap();
        for zone in fixture["zones"].as_array().unwrap() {
            let rule = LocalZone::parse(zone["rule"].as_str().unwrap()).unwrap();
            for case in zone["runs"].as_array().unwrap() {
                let schedule: Schedule = serde_json::from_value(case["schedule"].clone()).unwrap();
                let after = case["after"].as_f64().unwrap();
                let next = next_runs(&schedule, after, 12, &rule);
                let label = format!("{} {} {after}", zone["name"], case["schedule"]);
                let expected: Vec<f64> =
                    case["next"].as_array().unwrap().iter().map(|time| time.as_f64().unwrap()).collect();
                assert_eq!(next, expected, "{label}");
                assert_eq!(previous_run(&schedule, after, &rule), case["previous"].as_f64(), "{label}");
                let when: Vec<String> = next.iter().map(|time| when_text(*time, after, &rule)).collect();
                assert_eq!(serde_json::to_value(&when).unwrap(), case["when"], "{label}");
                let times: Vec<String> = next.iter().map(|time| time_text(*time, &rule)).collect();
                assert_eq!(serde_json::to_value(&times).unwrap(), case["times"], "{label}");
                assert_eq!(describe_schedule(&schedule), case["described"].as_str().unwrap(), "{label}");
            }
        }
    }
}
