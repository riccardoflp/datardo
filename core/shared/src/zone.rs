//! The local time zone of the system Datardo runs on, and the local fields of JavaScript's `Date` computed in it.
//!
//! The TypeScript core read the local time zone from its process (the system's zone, `TZ`) through `new Date(y, m, d,
//! h, mi)`, `getHours()` and the like. A feature reads no environment, so the zone is in its `Context`, as `now` is:
//! the application reads the system's zone and gives it as a POSIX TZ rule (`CET-1CEST,M3.5.0,M10.5.0/3`, the last
//! line of a TZif file), which [`LocalZone::parse`] and [`LocalZone::from_tzif`] read here.
//!
//! The arithmetic is JavaScript's: a month or a day out of its range carries over (`MakeDay`), a year from 0 to 99 is
//! 1900 plus it, and a local time is resolved as ECMA-262's `UTC(t)` resolves it: a time that happens twice when
//! daylight saving ends is its first, and a time daylight saving skips takes the offset before the change (02:30 is
//! 03:30).

use crate::js::{LAST_TIME, civil_from_days, days_from_civil};

/// Milliseconds in a day.
pub const DAY_MS: i64 = 86_400_000;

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

/// A local time zone: its standard offset and its daylight saving time, as a POSIX TZ rule says them. The default is
/// UTC.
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

impl Default for LocalZone {
    fn default() -> Self {
        Self::UTC
    }
}

impl LocalZone {
    /// Coordinated Universal Time.
    pub const UTC: Self = Self { standard: 0, daylight: None };

    /// Coordinated Universal Time: [`LocalZone::UTC`].
    #[must_use]
    pub const fn utc() -> Self {
        Self::UTC
    }

    /// The zone of a TZif file (`/etc/localtime`, a file of `/usr/share/zoneinfo`): the POSIX TZ rule of its footer,
    /// the text between the last two line feeds of a file of version 2 or later. None when the file is not TZif, is of
    /// version 1, or its footer is empty or not a rule.
    #[must_use]
    pub fn from_tzif(bytes: &[u8]) -> Option<Self> {
        if !bytes.starts_with(b"TZif") || bytes.get(4).is_none_or(|version| *version == 0) {
            return None;
        }
        let body = bytes.strip_suffix(b"\n")?;
        let start = body.iter().rposition(|byte| *byte == b'\n')? + 1;
        let footer = std::str::from_utf8(body.get(start..)?).ok()?;
        Self::parse(footer)
    }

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

    /// A time in milliseconds since 1970 moved to this zone's clock: the time plus the zone's offset at it, what the
    /// local getters of `Date` read their fields from. A time `Date` cannot hold is moved by the offset at 1970.
    #[must_use]
    pub fn local_ms(&self, time: f64) -> f64 {
        let held = if time.is_finite() && time.abs() <= LAST_TIME { time.trunc() } else { 0.0 };
        #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
        let offset = self.offset_ms(held as i64) as f64;
        time + offset
    }

    /// The local fields of a time in milliseconds since 1970, as `new Date(time)` gives them; none for an invalid
    /// date (`NaN`, or beyond what `Date` holds).
    #[must_use]
    pub fn fields(&self, time: f64) -> Option<LocalFields> {
        if !time.is_finite() || time.abs() > LAST_TIME {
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
        // Far beyond what `Date` holds (some 275,760 years either side of 1970): invalid, and kept from overflowing.
        if whole_year.unsigned_abs() > 1_000_000 {
            return None;
        }
        let first = days_from_civil(whole_year, month.rem_euclid(12) + 1, 1);
        let days = first.checked_add(date)?.checked_sub(1)?;
        let within = hours.checked_mul(3_600_000)?.checked_add(minutes.checked_mul(60_000)?)?;
        let local = days.checked_mul(DAY_MS)?.checked_add(within)?.checked_add(seconds.checked_mul(1000)?)?;
        // Far beyond what `Date` holds, whatever the offset: invalid, and kept from overflowing below.
        if local.unsigned_abs() > MOST_LOCAL_MS {
            return None;
        }
        #[allow(clippy::cast_precision_loss)]
        let utc = self.utc_of_local(local) as f64;
        (utc.abs() <= LAST_TIME).then_some(utc)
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

/// The day of the week of a day since 1970: 0 is Sunday.
fn weekday_of(days: i64) -> u8 {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let weekday = (days + 4).rem_euclid(7) as u8;
    weekday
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
    let january = days_from_civil(year, 1, 1);
    match day {
        RuleDay::Julian(day) => {
            let day = i64::from(day);
            january + day - 1 + i64::from(is_leap(year) && day >= 60)
        }
        RuleDay::Day(day) => january + i64::from(day),
        RuleDay::Month { month, week, weekday } => {
            let month = i64::from(month);
            let first = days_from_civil(year, month, 1);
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
    fn is_utc_by_default() {
        assert_eq!(LocalZone::utc(), LocalZone::UTC);
        assert_eq!(LocalZone::default(), LocalZone::UTC);
        assert_eq!(LocalZone::utc().offset_ms(1_700_000_000_000), 0);
        assert_eq!(LocalZone::utc().local_ms(1_700_000_000_000.5), 1_700_000_000_000.5);
    }

    #[test]
    fn reads_the_rule_in_the_footer_of_a_tzif_file() {
        let mut file = b"TZif2".to_vec();
        file.extend_from_slice(&[0; 40]);
        file.extend_from_slice(b"TZif2\0\0\n\nCET-1CEST,M3.5.0,M10.5.0/3\n");
        let rome = LocalZone::from_tzif(&file).unwrap();
        assert_eq!(Some(rome), LocalZone::parse("CET-1CEST,M3.5.0,M10.5.0/3"));
        // 2026-07-01T12:00Z is in summer time, 2026-01-01T12:00Z is not.
        assert_eq!(rome.offset_ms(1_782_907_200_000), 7_200_000);
        assert_eq!(rome.offset_ms(1_767_268_800_000), 3_600_000);
        let version_one = b"TZif\0\nUTC0\n".to_vec();
        for wrong in [&b""[..], b"not a zone\nUTC0\n", &version_one, b"TZif2 no footer", b"TZif2\n\n"] {
            assert_eq!(LocalZone::from_tzif(wrong), None, "{wrong:?}");
        }
    }
}
