//! Ported from `src/features/transfer/generate/draw.ts`
//! The random draws of generated values (`transfer.generate-values`): a seeded random source, and the characters,
//! words and shapes drawn from it. Ported from Mongoster's `src/shared/generate.ts`.
//!
//! The numbers are those of the TypeScript for the same seed: the same hash, the same generator, the same arithmetic
//! of 32-bit words, and the same order of the draws.

use super::words::{COMMON_WORDS, FIRST_NAMES, LAST_NAMES};
use datardo_shared::text_units::js_number_text;

/// The cyrb128 hash of a text, over its UTF-16 code units: four 32-bit words.
fn cyrb128(text: &str) -> [u32; 4] {
    let mut h1: u32 = 1_779_033_703;
    let mut h2: u32 = 3_144_134_277;
    let mut h3: u32 = 1_013_904_242;
    let mut h4: u32 = 2_773_480_762;
    for k in text.encode_utf16().map(u32::from) {
        h1 = h2 ^ (h1 ^ k).wrapping_mul(597_399_067);
        h2 = h3 ^ (h2 ^ k).wrapping_mul(2_869_860_233);
        h3 = h4 ^ (h3 ^ k).wrapping_mul(951_274_213);
        h4 = h1 ^ (h4 ^ k).wrapping_mul(2_716_044_179);
    }
    h1 = (h3 ^ (h1 >> 18)).wrapping_mul(597_399_067);
    h2 = (h4 ^ (h2 >> 22)).wrapping_mul(2_869_860_233);
    h3 = (h1 ^ (h3 >> 17)).wrapping_mul(951_274_213);
    h4 = (h2 ^ (h4 >> 19)).wrapping_mul(2_716_044_179);
    let a = h1 ^ h2 ^ h3 ^ h4;
    [a, h2 ^ a, h3 ^ a, h4 ^ a]
}

/// Numbers in [0, 1), from a seeded source: sfc32 over a cyrb128 hash of the seed's text. The same seed gives the
/// same numbers.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Random {
    a: u32,
    b: u32,
    c: u32,
    d: u32,
}

impl Random {
    /// The next number, in [0, 1).
    pub fn next_number(&mut self) -> f64 {
        let t = self.a.wrapping_add(self.b).wrapping_add(self.d);
        self.d = self.d.wrapping_add(1);
        self.a = self.b ^ (self.b >> 9);
        self.b = self.c.wrapping_add(self.c << 3);
        self.c = self.c.rotate_left(21).wrapping_add(t);
        f64::from(t) / 4_294_967_296.0
    }
}

/// A seeded random source. The TypeScript takes a text or a number, which it writes as `String(seed)` does: a number
/// is given here as that text (`js_number_text`).
#[must_use]
pub fn seeded_random(seed: &str) -> Random {
    let [a, b, c, d] = cyrb128(seed);
    Random { a, b, c, d }
}

/// One of the items, each as likely as its weight; the last when the draw falls beyond them, `None` when there are
/// none.
pub fn pick_weighted<'a, T>(random: &mut Random, items: &'a [T], weight: impl Fn(&T, usize) -> f64) -> Option<&'a T> {
    let total = items.iter().enumerate().fold(0.0, |sum, (index, item)| sum + weight(item, index));
    let mut left = random.next_number() * total;
    for (index, item) in items.iter().enumerate() {
        left -= weight(item, index);
        if left < 0.0 {
            return Some(item);
        }
    }
    items.last()
}

/// The hexadecimal digits, in lower case.
pub const HEX_DIGITS: &str = "0123456789abcdef";
const LOWER_LETTERS: &str = "abcdefghijklmnopqrstuvwxyz";

/// The character at `index` of an ASCII text, or `fallback`.
fn nth(text: &str, index: usize, fallback: char) -> char {
    text.as_bytes().get(index).map_or(fallback, |byte| char::from(*byte))
}

/// The length of a text as JavaScript counts it, in UTF-16 code units.
pub(crate) fn js_length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// The first letter in capital: the first UTF-16 code unit in upper case, as `charAt(0).toUpperCase()` writes it.
#[must_use]
pub fn capital(text: &str) -> String {
    let mut characters = text.chars();
    match characters.next() {
        Some(first) if first.len_utf16() == 1 => format!("{}{}", first.to_uppercase(), characters.as_str()),
        _ => text.to_owned(),
    }
}

/// The first UTF-16 code unit in lower case, as `charAt(0).toLowerCase()` writes it.
pub(crate) fn lower_first(text: &str) -> String {
    let mut characters = text.chars();
    match characters.next() {
        Some(first) if first.len_utf16() == 1 => format!("{}{}", first.to_lowercase(), characters.as_str()),
        _ => text.to_owned(),
    }
}

/// Lower-case letters, digits, `.` and `_` only: the text decomposed (NFD), what is not one of those removed.
#[must_use]
pub fn ascii(text: &str) -> String {
    text.chars()
        .filter_map(|character| {
            if character.is_ascii_lowercase() || character.is_ascii_digit() || character == '.' || character == '_' {
                Some(character)
            } else {
                decomposed_letter(character)
            }
        })
        .collect()
}

/// A JavaScript number as `ToUint32` makes it: whole, modulo 2³², 0 for what is not finite.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn to_uint32(n: f64) -> u32 {
    if !n.is_finite() {
        return 0;
    }
    n.trunc().rem_euclid(4_294_967_296.0) as u32
}

/// `n` as `width` hexadecimal digits (its last `width`; all of them when `width` is 0, as `slice(-0)` keeps them).
#[must_use]
pub fn hex(n: f64, width: usize) -> String {
    let digits = format!("{:0width$x}", to_uint32(n));
    if width == 0 {
        return digits;
    }
    digits.get(digits.len() - width..).unwrap_or(&digits).to_owned()
}

/// The words of the examples needed for text made of them.
const LEAST_VOCABULARY: usize = 8;

/// The draws of one generator, from its random source.
#[derive(Clone, Debug)]
pub struct Draw {
    /// The random source.
    pub random: Random,
}

impl Draw {
    /// The draws of a random source.
    #[must_use]
    pub fn new(random: Random) -> Self {
        Self { random }
    }

    /// The next number of the random source, in [0, 1).
    pub fn random(&mut self) -> f64 {
        self.random.next_number()
    }

    /// The index `Math.floor(random() * length)`.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
    fn index(&mut self, length: usize) -> usize {
        (self.random() * length as f64).floor() as usize
    }

    /// One of the items, `None` when there are none (a number is drawn all the same).
    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> Option<&'a T> {
        let index = self.index(items.len());
        items.get(index)
    }

    /// One of the texts, empty when there are none.
    pub fn pick_text<T: AsRef<str>>(&mut self, items: &[T]) -> String {
        self.pick(items).map(|item| item.as_ref().to_owned()).unwrap_or_default()
    }

    /// A whole number from 0 to `below` - 1.
    pub fn below(&mut self, below: f64) -> f64 {
        (self.random() * below).floor()
    }

    /// `count` decimal digits.
    pub fn digits(&mut self, count: usize) -> String {
        (0..count).map(|_| js_number_text(self.below(10.0))).collect()
    }

    /// `count` hexadecimal digits, in lower case.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub fn hex_chars(&mut self, count: usize) -> String {
        (0..count).map(|_| nth(HEX_DIGITS, self.below(16.0) as usize, '0')).collect()
    }

    /// A version-4 UUID, as text.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub fn uuid(&mut self) -> String {
        let drawn = self.hex_chars(32);
        let variant = nth(HEX_DIGITS, 8 + self.below(4.0) as usize, '8');
        let part = |from: usize, to: usize| drawn.get(from..to).unwrap_or_default();
        let text = format!("{}4{}{variant}{}", part(0, 12), part(13, 16), part(17, 32));
        let at = |from: usize, to: usize| text.get(from..to).unwrap_or_default();
        format!("{}-{}-{}-{}-{}", at(0, 8), at(8, 12), at(12, 16), at(16, 20), at(20, 32))
    }

    /// A number with as many digits as `digits` (1 to 9 for one digit), without leading zeros.
    #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
    pub fn number_like(&mut self, digits: &str) -> String {
        let length = js_length(digits).min(9) as i32;
        let low = if length == 1 { 1.0 } else { 10f64.powi(length - 1) };
        let drawn = self.below(10f64.powi(length) - low);
        js_number_text(low + drawn)
    }

    /// A word of the examples, or of the common words when they have few, now and then one of those.
    pub fn word<T: AsRef<str>>(&mut self, vocabulary: &[T]) -> String {
        if vocabulary.len() >= LEAST_VOCABULARY && self.random() < 0.9 {
            self.pick_text(vocabulary)
        } else {
            self.pick_text(COMMON_WORDS)
        }
    }

    /// A word close to `length` characters, when there is one.
    #[allow(clippy::cast_precision_loss)]
    pub fn word_near<T: AsRef<str>>(&mut self, vocabulary: &[T], length: f64) -> String {
        let distance = |word: &str| (js_length(word) as f64 - length).abs();
        let mut best = self.word(vocabulary);
        let mut tries = 0;
        while tries < 12 && distance(&best) > 1.0 {
            let word = self.word(vocabulary);
            if distance(&word) < distance(&best) {
                best = word;
            }
            tries += 1;
        }
        best
    }

    /// Words joined like the parts of `segment`, by `_` or `-`, at most 4.
    pub fn slug<T: AsRef<str>>(&mut self, segment: &str, vocabulary: &[T]) -> String {
        let separator = if segment.contains('_') { "_" } else { "-" };
        let parts = segment.split(['-', '_']).count().max(1);
        (0..parts.min(4)).map(|_| self.word(vocabulary)).collect::<Vec<_>>().join(separator)
    }

    /// A user name made of a first and a last name.
    pub fn username(&mut self) -> String {
        let first = ascii(&self.pick_text(FIRST_NAMES).to_lowercase());
        let last = ascii(&self.pick_text(LAST_NAMES).to_lowercase());
        let initial: String = first.chars().take(1).collect();
        // The three styles are made, and their digits drawn, before one is picked.
        let styles = [
            format!("{initial}{last}{}", self.digits(2)),
            format!("{first}.{last}"),
            format!("{first}{}", self.digits(3)),
        ];
        self.pick_text(&styles)
    }

    /// A character of the same kind as `character`: a digit, a hexadecimal letter, a letter of the same case.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn like(&mut self, character: u16, only_hex: bool) -> Vec<u16> {
        let Some(known) = u8::try_from(character).ok().filter(u8::is_ascii).map(char::from) else {
            return vec![character];
        };
        if known.is_ascii_digit() {
            return js_number_text(self.below(10.0)).encode_utf16().collect();
        }
        let letter = if only_hex && known.is_ascii_hexdigit() {
            nth(HEX_DIGITS, 10 + self.below(6.0) as usize, 'a')
        } else if known.is_ascii_alphabetic() {
            nth(LOWER_LETTERS, self.below(26.0) as usize, 'a')
        } else {
            return vec![character];
        };
        let letter = if known.is_ascii_uppercase() { letter.to_ascii_uppercase() } else { letter };
        letter.encode_utf16(&mut [0; 2]).to_vec()
    }

    /// The example with its digits and letters replaced by others of the same kind, except at the `fixed` positions
    /// (of UTF-16 code units); a phone keeps its `+<country>` prefix.
    pub fn mimic(&mut self, example: &str, phone: bool, fixed: Option<&[bool]>) -> String {
        let units: Vec<u16> = example.encode_utf16().collect();
        let keep = if phone && example.starts_with('+') {
            1 + example.chars().skip(1).take(3).take_while(char::is_ascii_digit).count()
        } else {
            0
        };
        let only_hex = !example.is_empty() && example.chars().all(|character| character.is_ascii_hexdigit());
        let mut made: Vec<u16> = units.get(..keep).unwrap_or_default().to_vec();
        for (index, unit) in units.iter().enumerate().skip(keep) {
            if fixed.and_then(|each| each.get(index)) == Some(&true) {
                made.push(*unit);
            } else {
                made.extend(self.like(*unit, only_hex));
            }
        }
        String::from_utf16_lossy(&made)
    }
}

/// The letter `a` to `z` a character decomposes to (its form NFD, without its marks), when it is one with marks.
fn decomposed_letter(character: char) -> Option<char> {
    let letter = match character {
        '\u{00E0}' | '\u{00E1}' | '\u{00E2}' | '\u{00E3}' | '\u{00E4}' | '\u{00E5}' | '\u{0101}' | '\u{0103}'
        | '\u{0105}' | '\u{01CE}' | '\u{01DF}' | '\u{01E1}' | '\u{01FB}' | '\u{0201}' | '\u{0203}' | '\u{0227}'
        | '\u{1E01}' | '\u{1EA1}' | '\u{1EA3}' | '\u{1EA5}' | '\u{1EA7}' | '\u{1EA9}' | '\u{1EAB}' | '\u{1EAD}'
        | '\u{1EAF}' | '\u{1EB1}' | '\u{1EB3}' | '\u{1EB5}' | '\u{1EB7}' => 'a',
        '\u{1E03}' | '\u{1E05}' | '\u{1E07}' => 'b',
        '\u{00E7}' | '\u{0107}' | '\u{0109}' | '\u{010B}' | '\u{010D}' | '\u{1E09}' => 'c',
        '\u{010F}' | '\u{1E0B}' | '\u{1E0D}' | '\u{1E0F}' | '\u{1E11}' | '\u{1E13}' => 'd',
        '\u{00E8}' | '\u{00E9}' | '\u{00EA}' | '\u{00EB}' | '\u{0113}' | '\u{0115}' | '\u{0117}' | '\u{0119}'
        | '\u{011B}' | '\u{0205}' | '\u{0207}' | '\u{0229}' | '\u{1E15}' | '\u{1E17}' | '\u{1E19}' | '\u{1E1B}'
        | '\u{1E1D}' | '\u{1EB9}' | '\u{1EBB}' | '\u{1EBD}' | '\u{1EBF}' | '\u{1EC1}' | '\u{1EC3}' | '\u{1EC5}'
        | '\u{1EC7}' => 'e',
        '\u{1E1F}' => 'f',
        '\u{011D}' | '\u{011F}' | '\u{0121}' | '\u{0123}' | '\u{01E7}' | '\u{01F5}' | '\u{1E21}' => 'g',
        '\u{0125}' | '\u{021F}' | '\u{1E23}' | '\u{1E25}' | '\u{1E27}' | '\u{1E29}' | '\u{1E2B}' | '\u{1E96}' => 'h',
        '\u{00EC}' | '\u{00ED}' | '\u{00EE}' | '\u{00EF}' | '\u{0129}' | '\u{012B}' | '\u{012D}' | '\u{012F}'
        | '\u{01D0}' | '\u{0209}' | '\u{020B}' | '\u{1E2D}' | '\u{1E2F}' | '\u{1EC9}' | '\u{1ECB}' => 'i',
        '\u{0135}' | '\u{01F0}' => 'j',
        '\u{0137}' | '\u{01E9}' | '\u{1E31}' | '\u{1E33}' | '\u{1E35}' => 'k',
        '\u{013A}' | '\u{013C}' | '\u{013E}' | '\u{1E37}' | '\u{1E39}' | '\u{1E3B}' | '\u{1E3D}' => 'l',
        '\u{1E3F}' | '\u{1E41}' | '\u{1E43}' => 'm',
        '\u{00F1}' | '\u{0144}' | '\u{0146}' | '\u{0148}' | '\u{01F9}' | '\u{1E45}' | '\u{1E47}' | '\u{1E49}'
        | '\u{1E4B}' => 'n',
        '\u{00F2}' | '\u{00F3}' | '\u{00F4}' | '\u{00F5}' | '\u{00F6}' | '\u{014D}' | '\u{014F}' | '\u{0151}'
        | '\u{01A1}' | '\u{01D2}' | '\u{01EB}' | '\u{01ED}' | '\u{020D}' | '\u{020F}' | '\u{022B}' | '\u{022D}'
        | '\u{022F}' | '\u{0231}' | '\u{1E4D}' | '\u{1E4F}' | '\u{1E51}' | '\u{1E53}' | '\u{1ECD}' | '\u{1ECF}'
        | '\u{1ED1}' | '\u{1ED3}' | '\u{1ED5}' | '\u{1ED7}' | '\u{1ED9}' | '\u{1EDB}' | '\u{1EDD}' | '\u{1EDF}'
        | '\u{1EE1}' | '\u{1EE3}' => 'o',
        '\u{1E55}' | '\u{1E57}' => 'p',
        '\u{0155}' | '\u{0157}' | '\u{0159}' | '\u{0211}' | '\u{0213}' | '\u{1E59}' | '\u{1E5B}' | '\u{1E5D}'
        | '\u{1E5F}' => 'r',
        '\u{015B}' | '\u{015D}' | '\u{015F}' | '\u{0161}' | '\u{0219}' | '\u{1E61}' | '\u{1E63}' | '\u{1E65}'
        | '\u{1E67}' | '\u{1E69}' => 's',
        '\u{0163}' | '\u{0165}' | '\u{021B}' | '\u{1E6B}' | '\u{1E6D}' | '\u{1E6F}' | '\u{1E71}' | '\u{1E97}' => 't',
        '\u{00F9}' | '\u{00FA}' | '\u{00FB}' | '\u{00FC}' | '\u{0169}' | '\u{016B}' | '\u{016D}' | '\u{016F}'
        | '\u{0171}' | '\u{0173}' | '\u{01B0}' | '\u{01D4}' | '\u{01D6}' | '\u{01D8}' | '\u{01DA}' | '\u{01DC}'
        | '\u{0215}' | '\u{0217}' | '\u{1E73}' | '\u{1E75}' | '\u{1E77}' | '\u{1E79}' | '\u{1E7B}' | '\u{1EE5}'
        | '\u{1EE7}' | '\u{1EE9}' | '\u{1EEB}' | '\u{1EED}' | '\u{1EEF}' | '\u{1EF1}' => 'u',
        '\u{1E7D}' | '\u{1E7F}' => 'v',
        '\u{0175}' | '\u{1E81}' | '\u{1E83}' | '\u{1E85}' | '\u{1E87}' | '\u{1E89}' | '\u{1E98}' => 'w',
        '\u{1E8B}' | '\u{1E8D}' => 'x',
        '\u{00FD}' | '\u{00FF}' | '\u{0177}' | '\u{0233}' | '\u{1E8F}' | '\u{1E99}' | '\u{1EF3}' | '\u{1EF5}'
        | '\u{1EF7}' | '\u{1EF9}' => 'y',
        '\u{017A}' | '\u{017C}' | '\u{017E}' | '\u{1E91}' | '\u{1E93}' | '\u{1E95}' => 'z',
        _ => return None,
    };
    Some(letter)
}

#[cfg(test)]
mod tests {
    use super::*;
    use datardo_shared::json::{Json, js_number};
    use serde_json::json;

    /// What the TypeScript drew, from `tests/fixtures/transfer/generate.json`.
    fn fixture() -> Json {
        serde_json::from_str(include_str!("../../../tests/fixtures/transfer/generate.json")).unwrap_or_default()
    }

    fn texts(value: &Json) -> Vec<String> {
        value
            .as_array()
            .map(|list| list.iter().filter_map(|each| each.as_str().map(str::to_owned)).collect())
            .unwrap_or_default()
    }

    #[test]
    fn gives_the_numbers_of_the_typescript_for_each_seed() {
        let randoms = fixture()["randoms"].as_array().cloned().unwrap_or_default();
        assert_eq!(randoms.len(), 7);
        for each in randoms {
            let seed = each["seed"].as_str().unwrap_or_default();
            let mut random = seeded_random(seed);
            // As the 32-bit words they are made of: serde_json may read the last digit of a fraction one unit off.
            let word = |number: f64| (number * 4_294_967_296.0).round();
            let numbers: Vec<f64> = (0..12).map(|_| word(random.next_number())).collect();
            let expected: Vec<f64> =
                each["numbers"].as_array().into_iter().flatten().filter_map(Json::as_f64).map(word).collect();
            assert_eq!(numbers, expected, "{seed:?}");
        }
    }

    #[test]
    #[allow(clippy::cast_precision_loss)]
    fn draws_what_the_typescript_draws_for_each_seed() {
        let draws = fixture()["draws"].as_array().cloned().unwrap_or_default();
        assert_eq!(draws.len(), 7);
        let greek = ["alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta", "theta", "iota"];
        for expected in draws {
            let seed = expected["seed"].as_str().unwrap_or_default();
            let mut draw = Draw::new(seeded_random(seed));
            let below: Vec<Json> = (0..5).map(|_| js_number(draw.below(1000.0))).collect();
            let fixed = [true, true, true, true, false, false, false, false];
            let made = json!({
                "seed": seed,
                "below": below,
                "digits": draw.digits(6),
                "hexChars": draw.hex_chars(10),
                "uuid": draw.uuid(),
                "numberLike": [draw.number_like("7"), draw.number_like("123"), draw.number_like("12345678901")],
                "word": [draw.word(COMMON_WORDS), draw.word(&greek)],
                "wordNear": draw.word_near(&["ab", "abcdefgh", "abcd", "abcdefghijklmn"], 9.0),
                "slug": [draw.slug::<&str>("one-two-three", &[]), draw.slug("a_b", &["x"])],
                "username": [draw.username(), draw.username(), draw.username()],
                "mimic": [
                    draw.mimic("AB-12cd", false, None),
                    draw.mimic("+39 333 1234567", true, None),
                    draw.mimic("deadBEEF01", false, None),
                    draw.mimic("x\u{1F600}Y9\u{E9}", false, None),
                    draw.mimic("ORD-0001", false, Some(&fixed)),
                ],
                "weighted": (0..5)
                    .map(|_| pick_weighted(&mut draw.random, &["a", "b", "c"], |_, index| (index + 1) as f64).copied())
                    .collect::<Vec<_>>(),
            });
            assert_eq!(made, expected, "{seed:?}");
        }
    }

    #[test]
    fn writes_capitals_ascii_and_hexadecimal_as_the_typescript_does() {
        let helpers = fixture()["helpers"].clone();
        let capitals: Vec<String> =
            ["hello", "\u{DF}a", "", "\u{E9}clair", "\u{1F600}x"].iter().map(|each| capital(each)).collect();
        assert_eq!(capitals, texts(&helpers["capital"]));
        let plain: Vec<String> = [
            "Jos\u{E9} M\u{FC}ller",
            "fran\u{E7}ois.o_k",
            "\u{C6}r\u{F8}",
            "\u{C0}\u{C9}\u{CE}\u{D5}\u{DC} \u{E0}\u{E9}\u{EE}\u{F5}\u{FC} \u{F1}\u{E7} \u{15F} \u{17E}",
        ]
        .iter()
        .map(|each| ascii(each))
        .collect();
        assert_eq!(plain, texts(&helpers["ascii"]));
        let digits: Vec<String> =
            [(255.0, 4), (-1.0, 8), (3.7, 2), (4_294_967_296.0 + 17.0, 2), (123_456.0, 3), (10.0, 0)]
                .iter()
                .map(|(n, width)| hex(*n, *width))
                .collect();
        assert_eq!(digits, texts(&helpers["hex"]));
    }
}
