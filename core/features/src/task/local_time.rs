//! The local time zone the schedules of tasks are in, and the local fields of JavaScript's `Date` computed in it.
//!
//! The TypeScript core read the local time zone from its process (the system's zone, `TZ`) through `new Date(y, m, d,
//! h, mi)`, `getHours()` and the like. A feature reads no environment, so the zone is given: as a POSIX TZ rule
//! (`CET-1CEST,M3.5.0,M10.5.0/3`, the last line of a TZif file), under `zone` in the answers or in the arguments the
//! feature was started with, as the facts on disk are; UTC when none is given. Not a port of a TypeScript file: it
//! belongs in `datardo-shared`, with the zone in the feature's `Context`, as `now` is.
//!
//! The arithmetic is JavaScript's: a month or a day out of its range carries over (`MakeDay`), a year from 0 to 99 is
//! 1900 plus it, and a local time is resolved as ECMA-262's `UTC(t)` resolves it: a time that happens twice when
//! daylight saving ends is its first, and a time daylight saving skips takes the offset before the change (02:30 is
//! 03:30).

use datardo_shared::feature::Answers;
use datardo_shared::json::Json;

/// Milliseconds in a day.
pub const DAY_MS: i64 = 86_400_000;

/// The largest time `Date` holds, in milliseconds either side of 1970.
const MOST_MS: f64 = 8.64e15;

/// The largest local time worth resolving: what `Date` holds, and two days for any offset.
const MOST_LOCAL_MS: u64 = 8_640_000_000_000_000 + 2 * 86_400_000;

/// The day of the year a change of daylight saving happens on, as a POSIX TZ rule writes it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RuleDay {
    /// `Jn`: the day from 1 to 365, February 29 never counted.
    Julian(u16),
    /// `n`: the day from 0 to 365, February 29 counted.
    Day(u16),
    /// `Mm.w.d`: the day `weekday` (0 is Sunday) of the week `week` (1 to 5, 5 the last) of the month `month` (1 to 12).
    Month {
        /// The month, from 1.
        month: u8,
        /// The week, from 1; 5 is the last.
        week: u8,
        /// The day of the week, 0 is Sunday.
        weekday: u8,
    },
}

/// A change of daylight saving: its day, and its time of the day in the local time before it, in seconds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Change {
    /// The day.
    pub day: RuleDay,
    /// The time of the day, in seconds; it may be negative or past 24 hours.
    pub time: i64,
}

/// The daylight saving time of a zone.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Daylight {
    /// Its offset, in seconds east of UTC.
    pub offset: i64,
    /// When it starts, in standard time.
    pub start: Change,
    /// When it ends, in daylight saving time.
    pub end: Change,
}

/// A local time zone: its standard offset and its daylight saving time, as a POSIX TZ rule says them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LocalZone {
    /// The standard offset, in seconds east of UTC.
    pub standard: i64,
    /// Its daylight saving time, when it has one.
    pub daylight: Option<Daylight>,
}

/// The local fields of a time, as the getters of `Date` give them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct LocalFields {
    /// `getFullYear()`.
    pub year: i64,
    /// `getMonth()`: 0 is January.
    pub month: i64,
    /// `getDate()`: from 1.
    pub date: i64,
    /// `getHours()`.
    pub hours: i64,
    /// `getMinutes()`.
    pub minutes: i64,
    /// `getSeconds()`.
    pub seconds: i64,
    /// `getDay()`: 0 is Sunday.
    pub weekday: u8,
}

impl LocalZone {
    /// Coordinated Universal Time.
    pub const UTC: Self = Self { standard: 0, daylight: None };

    /// The zone of a POSIX TZ rule: `CET-1CEST,M3.5.0,M10.5.0/3`, `EST5EDT,M3.2.0,M11.1.0`, `<+0530>-5:30`, `UTC0`.
    /// A zone with daylight saving but no rule takes the rule of the United States, as the C library does. None when
    /// the text is not a rule.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let mut rule = Rule { text: text.as_bytes(), at: 0 };
        rule.name()?;
        let standard = -rule.offset(24)?;
        if rule.done() {
            return Some(Self { standard, daylight: None });
        }
        rule.name()?;
        let offset = if rule.peek().is_some_and(|byte| byte.is_ascii_digit() || byte == b'+' || byte == b'-') {
            -rule.offset(24)?
        } else {
            standard + 3600
        };
        let (start, end) = if rule.done() {
            (
                Change { day: RuleDay::Month { month: 3, week: 2, weekday: 0 }, time: 7200 },
                Change { day: RuleDay::Month { month: 11, week: 1, weekday: 0 }, time: 7200 },
            )
        } else {
            rule.expect(b',')?;
            let start = rule.change()?;
            rule.expect(b',')?;
            let end = rule.change()?;
            (start, end)
        };
        rule.done().then_some(Self { standard, daylight: Some(Daylight { offset, start, end }) })
    }

    /// The offset from UTC at a time, in milliseconds east of UTC.
    #[must_use]
    pub fn offset_ms(&self, utc: i64) -> i64 {
        let Some(daylight) = self.daylight else {
            return self.standard * 1000;
        };
        let (year, _, _) = civil_from_days((utc + self.standard * 1000).div_euclid(DAY_MS));
        let start = rule_day(year, daylight.start.day) * DAY_MS + (daylight.start.time - self.standard) * 1000;
        let end = rule_day(year, daylight.end.day) * DAY_MS + (daylight.end.time - daylight.offset) * 1000;
        let saving = if start < end { start <= utc && utc < end } else { !(end <= utc && utc < start) };
        if saving { daylight.offset * 1000 } else { self.standard * 1000 }
    }

    /// The local fields of a time in milliseconds since 1970, as `new Date(time)` gives them; none for an invalid
    /// date (`NaN`, or beyond what `Date` holds).
    #[must_use]
    pub fn fields(&self, time: f64) -> Option<LocalFields> {
        if !time.is_finite() || time.abs() > MOST_MS {
            return None;
        }
        #[allow(clippy::cast_possible_truncation)]
        let utc = time.trunc() as i64;
        let local = utc + self.offset_ms(utc);
        let days = local.div_euclid(DAY_MS);
        let within = local.rem_euclid(DAY_MS);
        let (year, month, date) = civil_from_days(days);
        Some(LocalFields {
            year,
            month: month - 1,
            date,
            hours: within / 3_600_000,
            minutes: within / 60_000 % 60,
            seconds: within / 1000 % 60,
            weekday: weekday_of(days),
        })
    }

    /// `new Date(year, month, date, hours, minutes, seconds).getTime()`: the month from 0, every field carried over
    /// when out of its range; none for an invalid date.
    #[must_use]
    pub fn time(&self, year: i64, month: i64, date: i64, hours: i64, minutes: i64, seconds: i64) -> Option<f64> {
        let year = if (0..=99).contains(&year) { 1900 + year } else { year };
        let whole_year = year.checked_add(month.div_euclid(12))?;
        let first = days_from_civil(whole_year, month.rem_euclid(12) + 1, 1)?;
        let days = first.checked_add(date)?.checked_sub(1)?;
        let within = hours.checked_mul(3_600_000)?.checked_add(minutes.checked_mul(60_000)?)?;
        let local = days.checked_mul(DAY_MS)?.checked_add(within)?.checked_add(seconds.checked_mul(1000)?)?;
        // Far beyond what `Date` holds, whatever the offset: invalid, and kept from overflowing below.
        if local.unsigned_abs() > MOST_LOCAL_MS {
            return None;
        }
        #[allow(clippy::cast_precision_loss)]
        let utc = self.utc_of_local(local) as f64;
        (utc.abs() <= MOST_MS).then_some(utc)
    }

    /// The time of a local time, as ECMA-262's `UTC(t)` resolves it: of two, the first; in a gap, with the offset
    /// before it.
    fn utc_of_local(&self, local: i64) -> i64 {
        let before = self.offset_ms(local.saturating_sub(DAY_MS));
        let after = self.offset_ms(local.saturating_add(DAY_MS));
        [before, after]
            .into_iter()
            .filter(|offset| self.offset_ms(local - offset) == *offset)
            .map(|offset| local - offset)
            .min()
            .unwrap_or(local - before)
    }
}

/// The zone a plan was given: `answers.zone`, else `args.zone`, a POSIX TZ rule; UTC when none is given or it is not
/// a rule.
#[must_use]
pub fn zone_of(answers: &Answers) -> LocalZone {
    let given = answers
        .get("zone")
        .filter(|zone| !zone.is_null())
        .or_else(|| answers.get("args").and_then(Json::as_object).and_then(|args| args.get("zone")));
    given.and_then(Json::as_str).and_then(LocalZone::parse).unwrap_or(LocalZone::UTC)
}

/// The day of the week of a day since 1970: 0 is Sunday.
fn weekday_of(days: i64) -> u8 {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let weekday = (days + 4).rem_euclid(7) as u8;
    weekday
}

/// The days since 1970 of a date of the proleptic Gregorian calendar, the month from 1.
fn days_from_civil(year: i64, month: i64, date: i64) -> Option<i64> {
    let year = if month <= 2 { year.checked_sub(1)? } else { year };
    let era = year.div_euclid(400);
    let of_era = year.rem_euclid(400);
    let shifted = if month > 2 { month - 3 } else { month + 9 };
    let of_year = (153 * shifted + 2) / 5 + date - 1;
    let of_cycle = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    era.checked_mul(146_097)?.checked_add(of_cycle)?.checked_sub(719_468)
}

/// The date of a day since 1970: year, month from 1, day from 1.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let of_era = days.rem_euclid(146_097);
    let of_cycle = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * of_cycle + of_cycle / 4 - of_cycle / 100);
    let shifted = (5 * of_year + 2) / 153;
    let date = of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 { shifted + 3 } else { shifted - 9 };
    let year = of_cycle + era * 400;
    (if month <= 2 { year + 1 } else { year }, month, date)
}

fn is_leap(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

fn month_length(year: i64, month: i64) -> i64 {
    match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// The days since 1970 of the day of a rule in a year.
fn rule_day(year: i64, day: RuleDay) -> i64 {
    let january = days_from_civil(year, 1, 1).unwrap_or_default();
    match day {
        RuleDay::Julian(day) => {
            let day = i64::from(day);
            january + day - 1 + i64::from(is_leap(year) && day >= 60)
        }
        RuleDay::Day(day) => january + i64::from(day),
        RuleDay::Month { month, week, weekday } => {
            let month = i64::from(month);
            let first = days_from_civil(year, month, 1).unwrap_or_default();
            let shift = (i64::from(weekday) - i64::from(weekday_of(first))).rem_euclid(7);
            let mut found = first + shift + (i64::from(week) - 1) * 7;
            while found >= first + month_length(year, month) {
                found -= 7;
            }
            found
        }
    }
}

/// A POSIX TZ rule being read.
struct Rule<'a> {
    text: &'a [u8],
    at: usize,
}

impl Rule<'_> {
    fn peek(&self) -> Option<u8> {
        self.text.get(self.at).copied()
    }

    fn done(&self) -> bool {
        self.at >= self.text.len()
    }

    fn expect(&mut self, byte: u8) -> Option<()> {
        (self.peek() == Some(byte)).then(|| self.at += 1)
    }

    /// A name: three letters or more, or anything of letters, digits, `+` and `-` between `<` and `>`.
    fn name(&mut self) -> Option<()> {
        let start = self.at;
        if self.expect(b'<').is_some() {
            while self.peek().is_some_and(|byte| byte.is_ascii_alphanumeric() || byte == b'+' || byte == b'-') {
                self.at += 1;
            }
            let long = self.at - start > 3;
            self.expect(b'>')?;
            return long.then_some(());
        }
        while self.peek().is_some_and(|byte| byte.is_ascii_alphabetic()) {
            self.at += 1;
        }
        (self.at - start >= 3).then_some(())
    }

    fn number(&mut self, most_digits: usize) -> Option<i64> {
        let start = self.at;
        while self.peek().is_some_and(|byte| byte.is_ascii_digit()) && self.at - start < most_digits {
            self.at += 1;
        }
        let digits = self.text.get(start..self.at)?;
        if digits.is_empty() {
            return None;
        }
        digits.iter().try_fold(0_i64, |value, digit| value.checked_mul(10)?.checked_add(i64::from(*digit - b'0')))
    }

    /// `[+-]hh[:mm[:ss]]`, in seconds, the hours at most `most_hours`.
    fn offset(&mut self, most_hours: i64) -> Option<i64> {
        let sign = match self.peek() {
            Some(b'-') => {
                self.at += 1;
                -1
            }
            Some(b'+') => {
                self.at += 1;
                1
            }
            _ => 1,
        };
        let hours = self.number(3)?;
        let mut seconds = hours * 3600;
        if self.expect(b':').is_some() {
            seconds += self.number(2).filter(|minutes| *minutes < 60)? * 60;
            if self.expect(b':').is_some() {
                seconds += self.number(2).filter(|value| *value < 60)?;
            }
        }
        (hours <= most_hours).then_some(sign * seconds)
    }

    /// A day and its optional `/time`, 02:00 when none is written.
    fn change(&mut self) -> Option<Change> {
        let day = match self.peek()? {
            b'J' => {
                self.at += 1;
                RuleDay::Julian(u16::try_from(self.number(3)?).ok().filter(|day| (1..=365).contains(day))?)
            }
            b'M' => {
                self.at += 1;
                let month = u8::try_from(self.number(2)?).ok().filter(|month| (1..=12).contains(month))?;
                self.expect(b'.')?;
                let week = u8::try_from(self.number(1)?).ok().filter(|week| (1..=5).contains(week))?;
                self.expect(b'.')?;
                let weekday = u8::try_from(self.number(1)?).ok().filter(|weekday| *weekday <= 6)?;
                RuleDay::Month { month, week, weekday }
            }
            _ => RuleDay::Day(u16::try_from(self.number(3)?).ok().filter(|day| *day <= 365)?),
        };
        let time = if self.expect(b'/').is_some() { self.offset(167)? } else { 7200 };
        Some(Change { day, time })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic)]
mod tests {
    use super::*;
    use serde_json::Value;

    /// What `node` gave for the zones of the fixture (`scripts/fixtures/task.ts`).
    const FIXTURE: &str = include_str!("../../tests/fixtures/task/local-time.json");

    fn number(value: &Value) -> i64 {
        value.as_i64().unwrap_or_default()
    }

    #[test]
    fn resolves_local_times_as_javascript_does_in_each_zone() {
        let fixture: Value = serde_json::from_str(FIXTURE).unwrap();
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
    fn reads_the_rules_it_is_given_and_refuses_others() {
        assert_eq!(LocalZone::parse("UTC0"), Some(LocalZone::UTC));
        assert_eq!(LocalZone::parse("<+0530>-5:30").map(|zone| zone.standard), Some(19_800));
        assert_eq!(
            LocalZone::parse("EST5EDT").and_then(|zone| zone.daylight).map(|daylight| daylight.offset),
            Some(-14_400)
        );
        for wrong in ["", "CET", "CE-1", "CET-1CEST,M3.5.0", "CET-1CEST,M13.5.0,M10.5.0", "Europe/Rome"] {
            assert_eq!(LocalZone::parse(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn takes_the_zone_from_the_answers_then_the_arguments_else_utc() {
        let answers = |value: Value| value.as_object().cloned().unwrap();
        let rome = LocalZone::parse("CET-1CEST,M3.5.0,M10.5.0/3");
        assert_eq!(Some(zone_of(&answers(serde_json::json!({ "zone": "CET-1CEST,M3.5.0,M10.5.0/3" })))), rome);
        assert_eq!(
            Some(zone_of(&answers(serde_json::json!({ "args": { "zone": "CET-1CEST,M3.5.0,M10.5.0/3" } })))),
            rome
        );
        assert_eq!(zone_of(&answers(serde_json::json!({ "args": {} }))), LocalZone::UTC);
    }
}
