//! V8's reader of dates (`src/date/dateparser*`), step by step: first an ISO 8601 date and time as ECMAScript writes
//! it, then, for what is left, the forms browsers have always read. What [`super::date_parse`] reads a text with.

use super::is_js_space;


/// What a date is made of; the offset from UTC in seconds, `None` for local time.
pub(super) struct Parts {
    pub year: f64,
    pub month: f64,
    pub day: f64,
    pub hour: f64,
    pub minute: f64,
    pub second: f64,
    pub millisecond: f64,
    pub offset_seconds: Option<f64>,
}

/// A missing value.
const NONE: i64 = i32::MAX as i64;

/// The digits of a number that are read; the others are skipped.
const MAX_SIGNIFICANT_DIGITS: usize = 9;

fn between(x: i64, low: i64, high: i64) -> bool {
    (low..=high).contains(&x)
}

fn is_minute(x: i64) -> bool {
    between(x, 0, 59)
}

fn is_hour(x: i64) -> bool {
    between(x, 0, 23)
}

fn is_second(x: i64) -> bool {
    between(x, 0, 59)
}

fn is_month(x: i64) -> bool {
    between(x, 1, 12)
}

fn is_day(x: i64) -> bool {
    between(x, 1, 31)
}

fn is_line_terminator(character: u32) -> bool {
    matches!(character, 0x0A | 0x0D | 0x2028 | 0x2029)
}

fn is_white_space(character: u32) -> bool {
    char::from_u32(character).is_some_and(is_js_space) && !is_line_terminator(character)
}

fn is_white_space_or_line_terminator(character: u32) -> bool {
    char::from_u32(character).is_some_and(is_js_space)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum KeywordType {
    Invalid,
    MonthName,
    TimeZoneName,
    TimeSeparator,
    AmPm,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Token {
    Invalid,
    Unknown,
    Number { value: i64, length: usize },
    Symbol(u32),
    WhiteSpace,
    EndOfInput,
    Keyword { kind: KeywordType, value: i64, length: usize },
}

impl Token {
    fn is_number(self) -> bool {
        matches!(self, Self::Number { .. })
    }

    fn number(self) -> i64 {
        match self {
            Self::Number { value, .. } => value,
            _ => 0,
        }
    }

    fn is_fixed_length_number(self, wanted: usize) -> bool {
        matches!(self, Self::Number { length, .. } if length == wanted)
    }

    fn is_symbol(self, symbol: char) -> bool {
        self == Self::Symbol(u32::from(symbol))
    }

    fn is_ascii_sign(self) -> bool {
        self.is_symbol('+') || self.is_symbol('-')
    }

    fn ascii_sign(self) -> i64 {
        if self.is_symbol('-') { -1 } else { 1 }
    }

    fn is_keyword_type(self, wanted: KeywordType) -> bool {
        matches!(self, Self::Keyword { kind, .. } if kind == wanted)
    }

    fn is_keyword_z(self) -> bool {
        self == Self::Keyword { kind: KeywordType::TimeZoneName, value: 0, length: 1 }
    }
}

/// The keywords, by the first three letters of a word in lower case.
const KEYWORDS: [([u32; 3], KeywordType, i64); 27] = {
    use KeywordType::{AmPm, MonthName, TimeSeparator, TimeZoneName};
    const fn word(text: &[u8]) -> [u32; 3] {
        let mut out = [0u32; 3];
        let mut index = 0;
        while index < text.len() && index < 3 {
            out[index] = text[index] as u32;
            index += 1;
        }
        out
    }
    [
        (word(b"jan"), MonthName, 1),
        (word(b"feb"), MonthName, 2),
        (word(b"mar"), MonthName, 3),
        (word(b"apr"), MonthName, 4),
        (word(b"may"), MonthName, 5),
        (word(b"jun"), MonthName, 6),
        (word(b"jul"), MonthName, 7),
        (word(b"aug"), MonthName, 8),
        (word(b"sep"), MonthName, 9),
        (word(b"oct"), MonthName, 10),
        (word(b"nov"), MonthName, 11),
        (word(b"dec"), MonthName, 12),
        (word(b"am"), AmPm, 0),
        (word(b"pm"), AmPm, 12),
        (word(b"ut"), TimeZoneName, 0),
        (word(b"utc"), TimeZoneName, 0),
        (word(b"z"), TimeZoneName, 0),
        (word(b"gmt"), TimeZoneName, 0),
        (word(b"cdt"), TimeZoneName, -5),
        (word(b"cst"), TimeZoneName, -6),
        (word(b"edt"), TimeZoneName, -4),
        (word(b"est"), TimeZoneName, -5),
        (word(b"mdt"), TimeZoneName, -6),
        (word(b"mst"), TimeZoneName, -7),
        (word(b"pdt"), TimeZoneName, -7),
        (word(b"pst"), TimeZoneName, -8),
        (word(b"t"), TimeSeparator, 0),
    ]
};

fn lookup(prefix: [u32; 3], length: usize) -> (KeywordType, i64) {
    KEYWORDS
        .iter()
        .find(|(word, kind, _)| *word == prefix && (length <= 3 || *kind == KeywordType::MonthName))
        .map_or((KeywordType::Invalid, 0), |(_, kind, value)| (*kind, *value))
}

/// The characters, one UTF-16 unit at a time; 0 is the end, as in V8.
struct Reader<'a> {
    units: &'a [u16],
    index: usize,
    ch: u32,
}

impl Reader<'_> {
    fn next(&mut self) {
        self.ch = self.units.get(self.index).map_or(0, |unit| u32::from(*unit));
        self.index += 1;
    }

    fn is_digit(&self) -> bool {
        (u32::from(b'0')..=u32::from(b'9')).contains(&self.ch)
    }

    fn skip(&mut self, character: char) -> bool {
        if self.ch == u32::from(character) {
            self.next();
            true
        } else {
            false
        }
    }

    fn read_unsigned_numeral(&mut self) -> i64 {
        let mut number = 0;
        let mut count = 0;
        while self.ch == u32::from(b'0') {
            self.next();
        }
        while self.is_digit() {
            if count < MAX_SIGNIFICANT_DIGITS {
                number = number * 10 + i64::from(self.ch - u32::from(b'0'));
            }
            count += 1;
            self.next();
        }
        number
    }

    fn is_word_character(&self) -> bool {
        self.ch >= u32::from(b'A') && !is_white_space(self.ch)
    }

    fn read_word(&mut self) -> ([u32; 3], usize) {
        let mut prefix = [0u32; 3];
        let mut length = 0;
        while self.is_word_character() {
            if let Some(slot) = prefix.get_mut(length) {
                *slot = self.ch | 0x20;
            }
            length += 1;
            self.next();
        }
        (prefix, length)
    }

    fn skip_parentheses(&mut self) -> bool {
        if self.ch != u32::from(b'(') {
            return false;
        }
        let mut balance = 0;
        loop {
            if self.ch == u32::from(b')') {
                balance -= 1;
            } else if self.ch == u32::from(b'(') {
                balance += 1;
            }
            self.next();
            if balance <= 0 || self.ch == 0 {
                return true;
            }
        }
    }

    fn scan(&mut self) -> Token {
        let before = self.index;
        if self.ch == 0 {
            return Token::EndOfInput;
        }
        if self.is_digit() {
            let value = self.read_unsigned_numeral();
            return Token::Number { value, length: self.index - before };
        }
        for symbol in [':', '-', '+', '.', ')'] {
            if self.skip(symbol) {
                return Token::Symbol(u32::from(symbol));
            }
        }
        if self.is_word_character() {
            let (prefix, length) = self.read_word();
            let (kind, value) = lookup(prefix, length);
            return Token::Keyword { kind, value, length };
        }
        if is_white_space_or_line_terminator(self.ch) {
            self.next();
            return Token::WhiteSpace;
        }
        if self.skip_parentheses() {
            return Token::Unknown;
        }
        self.next();
        Token::Unknown
    }
}

struct Tokenizer<'a> {
    reader: Reader<'a>,
    next: Token,
}

impl Tokenizer<'_> {
    fn next(&mut self) -> Token {
        let result = self.next;
        self.next = self.reader.scan();
        result
    }

    fn peek(&self) -> Token {
        self.next
    }

    fn skip_symbol(&mut self, symbol: char) -> bool {
        if self.next.is_symbol(symbol) {
            self.next = self.reader.scan();
            true
        } else {
            false
        }
    }
}

struct TimeZone {
    sign: i64,
    hour: i64,
    minute: i64,
}

impl TimeZone {
    fn set(&mut self, offset_in_hours: i64) {
        self.sign = if offset_in_hours < 0 { -1 } else { 1 };
        self.hour = offset_in_hours * self.sign;
        self.minute = 0;
    }

    fn set_sign(&mut self, sign: i64) {
        self.sign = if sign < 0 { -1 } else { 1 };
    }

    fn is_expecting(&self, n: i64) -> bool {
        self.hour != NONE && self.minute == NONE && is_minute(n)
    }

    fn is_utc(&self) -> bool {
        self.hour == 0 && self.minute == 0
    }

    fn is_empty(&self) -> bool {
        self.hour == NONE
    }

    fn write(&mut self) -> Option<Option<f64>> {
        if self.sign == NONE {
            return Some(None);
        }
        if self.hour == NONE {
            self.hour = 0;
        }
        if self.minute == NONE {
            self.minute = 0;
        }
        // Unsigned arithmetic of 32 bits, as V8 does it to avoid an overflow.
        let hour = u32::try_from(self.hour.rem_euclid(1 << 32)).unwrap_or(0);
        let minute = u32::try_from(self.minute.rem_euclid(1 << 32)).unwrap_or(0);
        let total = hour.wrapping_mul(3600).wrapping_add(minute.wrapping_mul(60));
        if total > i32::MAX as u32 {
            return None;
        }
        let total = i64::from(total);
        Some(Some(if self.sign < 0 { -total } else { total } as f64))
    }
}

struct Time {
    components: [i64; 4],
    index: usize,
    hour_offset: i64,
}

impl Time {
    fn is_empty(&self) -> bool {
        self.index == 0
    }

    fn is_expecting(&self, n: i64) -> bool {
        (self.index == 1 && is_minute(n))
            || (self.index == 2 && is_second(n))
            || (self.index == 3 && between(n, 0, 999))
    }

    fn add(&mut self, n: i64) -> bool {
        match self.components.get_mut(self.index) {
            Some(slot) => {
                *slot = n;
                self.index += 1;
                true
            }
            None => false,
        }
    }

    fn add_final(&mut self, n: i64) -> bool {
        if !self.add(n) {
            return false;
        }
        while self.add(0) {}
        true
    }

    fn write(&mut self) -> Option<[i64; 4]> {
        while self.add(0) {}
        let [mut hour, minute, second, millisecond] = self.components;
        if self.hour_offset != NONE {
            if !between(hour, 0, 12) {
                return None;
            }
            hour %= 12;
            hour += self.hour_offset;
        }
        if !(is_hour(hour) && is_minute(minute) && is_second(second) && between(millisecond, 0, 999))
            && (hour != 24 || minute != 0 || second != 0 || millisecond != 0)
        {
            return None;
        }
        Some([hour, minute, second, millisecond])
    }
}

struct Day {
    components: [i64; 3],
    index: usize,
    named_month: i64,
    is_iso_date: bool,
}

impl Day {
    fn is_empty(&self) -> bool {
        self.index == 0
    }

    fn add(&mut self, n: i64) -> bool {
        match self.components.get_mut(self.index) {
            Some(slot) => {
                *slot = n;
                self.index += 1;
                true
            }
            None => false,
        }
    }

    fn write(&mut self) -> Option<[i64; 3]> {
        if self.index < 1 {
            return None;
        }
        // V8 fills the missing parts with 1 and then reads its count, always 3: "Jan 5" is in 2001.
        while self.add(1) {}
        let used = self.index;
        let [first, second, third] = self.components;
        let mut year = 0;
        let month;
        let day;
        if self.named_month == NONE {
            if self.is_iso_date || (used == 3 && !is_day(first)) {
                year = first;
                month = second;
                day = third;
            } else {
                month = first;
                day = second;
                if used == 3 {
                    year = third;
                }
            }
        } else {
            month = self.named_month;
            if used == 1 {
                day = first;
            } else if !is_day(first) {
                year = first;
                day = second;
            } else {
                day = first;
                year = second;
            }
        }
        if !self.is_iso_date {
            if between(year, 0, 49) {
                year += 2000;
            } else if between(year, 50, 99) {
                year += 1900;
            }
        }
        if !is_month(month) || !is_day(day) {
            return None;
        }
        Some([year, month - 1, day])
    }
}

fn read_milliseconds(token: Token) -> i64 {
    let Token::Number { value, length } = token else {
        return 0;
    };
    let mut number = value;
    if length == 1 {
        number *= 100;
    } else if length == 2 {
        number *= 10;
    } else if length > 3 {
        let mut length = length.min(MAX_SIGNIFICANT_DIGITS);
        let mut factor = 1;
        while length > 3 {
            factor *= 10;
            length -= 1;
        }
        number /= factor;
    }
    number
}

/// The ES5 ISO 8601 date and time; the token the legacy reader goes on from, `Invalid` when the text cannot be a
/// date, `EndOfInput` when it was read whole.
fn parse_es5(scanner: &mut Tokenizer<'_>, day: &mut Day, time: &mut Time, zone: &mut TimeZone) -> Token {
    if scanner.peek().is_ascii_sign() {
        let sign_token = scanner.next();
        if !scanner.peek().is_fixed_length_number(6) {
            return sign_token;
        }
        let sign = sign_token.ascii_sign();
        let year = scanner.next().number();
        if sign < 0 && year == 0 {
            return sign_token;
        }
        day.add(sign * year);
    } else if scanner.peek().is_fixed_length_number(4) {
        day.add(scanner.next().number());
    } else {
        return scanner.next();
    }
    if scanner.skip_symbol('-') {
        if !scanner.peek().is_fixed_length_number(2) || !is_month(scanner.peek().number()) {
            return scanner.next();
        }
        day.add(scanner.next().number());
        if scanner.skip_symbol('-') {
            if !scanner.peek().is_fixed_length_number(2) || !is_day(scanner.peek().number()) {
                return scanner.next();
            }
            day.add(scanner.next().number());
        }
    }
    if !scanner.peek().is_keyword_type(KeywordType::TimeSeparator) {
        if scanner.peek() != Token::EndOfInput {
            return scanner.next();
        }
    } else {
        scanner.next();
        if !scanner.peek().is_fixed_length_number(2) || !between(scanner.peek().number(), 0, 24) {
            return Token::Invalid;
        }
        let hour_is_24 = scanner.peek().number() == 24;
        time.add(scanner.next().number());
        if !scanner.skip_symbol(':') {
            return Token::Invalid;
        }
        if !scanner.peek().is_fixed_length_number(2)
            || !is_minute(scanner.peek().number())
            || (hour_is_24 && scanner.peek().number() > 0)
        {
            return Token::Invalid;
        }
        time.add(scanner.next().number());
        if scanner.skip_symbol(':') {
            if !scanner.peek().is_fixed_length_number(2)
                || !is_second(scanner.peek().number())
                || (hour_is_24 && scanner.peek().number() > 0)
            {
                return Token::Invalid;
            }
            time.add(scanner.next().number());
            if scanner.skip_symbol('.') {
                if !scanner.peek().is_number() || (hour_is_24 && scanner.peek().number() > 0) {
                    return Token::Invalid;
                }
                time.add(read_milliseconds(scanner.next()));
            }
        }
        if scanner.peek().is_keyword_z() {
            scanner.next();
            zone.set(0);
        } else if scanner.peek().is_symbol('+') || scanner.peek().is_symbol('-') {
            zone.set_sign(if scanner.next().is_symbol('+') { 1 } else { -1 });
            if scanner.peek().is_fixed_length_number(4) {
                let hour_minute = scanner.next().number();
                let (hour, minute) = (hour_minute / 100, hour_minute % 100);
                if !is_hour(hour) || !is_minute(minute) {
                    return Token::Invalid;
                }
                zone.hour = hour;
                zone.minute = minute;
            } else {
                if !scanner.peek().is_fixed_length_number(2) || !is_hour(scanner.peek().number()) {
                    return Token::Invalid;
                }
                zone.hour = scanner.next().number();
                if !scanner.skip_symbol(':') {
                    return Token::Invalid;
                }
                if !scanner.peek().is_fixed_length_number(2) || !is_minute(scanner.peek().number()) {
                    return Token::Invalid;
                }
                zone.minute = scanner.next().number();
            }
        }
        if scanner.peek() != Token::EndOfInput {
            return Token::Invalid;
        }
    }
    // A date alone without an offset is UTC; a date and time without one is local time.
    if zone.is_empty() && time.is_empty() {
        zone.set(0);
    }
    day.is_iso_date = true;
    Token::EndOfInput
}

/// The parts of a date, or `None` when V8 cannot read the text.
#[allow(clippy::too_many_lines)]
pub(super) fn parse(units: &[u16]) -> Option<Parts> {
    let mut reader = Reader { units, index: 0, ch: 0 };
    reader.next();
    let first = reader.scan();
    let mut scanner = Tokenizer { reader, next: first };
    let mut zone = TimeZone { sign: NONE, hour: NONE, minute: NONE };
    let mut time = Time { components: [0; 4], index: 0, hour_offset: NONE };
    let mut day = Day { components: [0; 3], index: 0, named_month: NONE, is_iso_date: false };

    let mut token = parse_es5(&mut scanner, &mut day, &mut time, &mut zone);
    if token == Token::Invalid {
        return None;
    }
    let mut has_read_number = !day.is_empty();
    while token != Token::EndOfInput {
        match token {
            Token::Number { value: n, .. } => {
                has_read_number = true;
                if scanner.skip_symbol(':') {
                    if scanner.skip_symbol(':') {
                        if !time.is_empty() {
                            return None;
                        }
                        time.add(n);
                        time.add(0);
                    } else {
                        if !time.add(n) {
                            return None;
                        }
                        if scanner.peek().is_symbol('.') {
                            scanner.next();
                        }
                    }
                } else if scanner.skip_symbol('.') && time.is_expecting(n) {
                    time.add(n);
                    if !scanner.peek().is_number() {
                        return None;
                    }
                    let milliseconds = read_milliseconds(scanner.next());
                    if milliseconds < 0 {
                        return None;
                    }
                    time.add_final(milliseconds);
                } else if zone.is_expecting(n) {
                    zone.minute = n;
                } else if time.is_expecting(n) {
                    time.add_final(n);
                    let peek = scanner.peek();
                    if peek != Token::EndOfInput
                        && peek != Token::WhiteSpace
                        && !peek.is_keyword_z()
                        && !peek.is_ascii_sign()
                    {
                        return None;
                    }
                } else {
                    if !day.add(n) {
                        return None;
                    }
                    scanner.skip_symbol('-');
                }
            }
            Token::Keyword { kind, value, .. } => {
                if kind == KeywordType::AmPm && !time.is_empty() {
                    time.hour_offset = value;
                } else if kind == KeywordType::MonthName {
                    day.named_month = value;
                    scanner.skip_symbol('-');
                } else if kind == KeywordType::TimeZoneName && has_read_number {
                    zone.set(value);
                } else {
                    // Words are allowed only before the first number, and apart from it.
                    if has_read_number || scanner.peek().is_number() {
                        return None;
                    }
                }
            }
            _ if token.is_ascii_sign() && (zone.is_utc() || !time.is_empty()) => {
                // An offset from UTC, only after UTC or a time.
                zone.set_sign(token.ascii_sign());
                let mut n = 0;
                let mut length = 0;
                if scanner.peek().is_number()
                    && let Token::Number { value, length: count } = scanner.next()
                {
                    n = value;
                    length = count;
                }
                has_read_number = true;
                if scanner.peek().is_symbol(':') {
                    zone.hour = n;
                    zone.minute = NONE;
                } else if length == 1 || length == 2 {
                    zone.hour = n;
                    zone.minute = 0;
                } else if length == 3 || length == 4 {
                    zone.hour = n / 100;
                    zone.minute = n % 100;
                } else {
                    return None;
                }
            }
            _ if (token.is_ascii_sign() || token.is_symbol(')')) && has_read_number => return None,
            _ => {}
        }
        token = scanner.next();
    }

    let [year, month, day_of_month] = day.write()?;
    let [hour, minute, second, millisecond] = time.write()?;
    let offset_seconds = zone.write()?;
    #[allow(clippy::cast_precision_loss)]
    Some(Parts {
        year: year as f64,
        month: month as f64,
        day: day_of_month as f64,
        hour: hour as f64,
        minute: minute as f64,
        second: second as f64,
        millisecond: millisecond as f64,
        offset_seconds,
    })
}
