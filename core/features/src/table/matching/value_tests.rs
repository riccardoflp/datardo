//! Ported from `src/features/table/matching/value-tests.ts`
//! The operators of a filter that test one value by itself (`table.match`): `$type` by the exact BSON type, `$mod` on
//! the integer part, `$size` of an array.

use super::order::{Found, Numeric, Unreadable, numeric_of, type_of};
use super::refusal::{FilterRefusal, refuse_filter};
use crate::js_like::json_text;
use crate::query::mongosh::ejson::BsonType;
use crate::table::text::match_ as text;
use datardo_shared::json::Json;
use datardo_shared::text_units::js_number_text;

/// A test of one value.
pub type ValueTest = Box<dyn Fn(Found<'_>) -> Result<bool, Unreadable> + Send + Sync>;

/// The numbers MongoDB gives the BSON types, which `$type` accepts as well as the names.
const TYPE_NUMBERS: [(BsonType, f64); 21] = [
    (BsonType::Double, 1.0),
    (BsonType::String, 2.0),
    (BsonType::Object, 3.0),
    (BsonType::Array, 4.0),
    (BsonType::BinData, 5.0),
    (BsonType::Undefined, 6.0),
    (BsonType::ObjectId, 7.0),
    (BsonType::Bool, 8.0),
    (BsonType::Date, 9.0),
    (BsonType::Null, 10.0),
    (BsonType::Regex, 11.0),
    (BsonType::DbPointer, 12.0),
    (BsonType::Javascript, 13.0),
    (BsonType::Symbol, 14.0),
    (BsonType::JavascriptWithScope, 15.0),
    (BsonType::Int, 16.0),
    (BsonType::Timestamp, 17.0),
    (BsonType::Long, 18.0),
    (BsonType::Decimal, 19.0),
    (BsonType::MinKey, -1.0),
    (BsonType::MaxKey, 127.0),
];

const NUMBER_TYPES: [BsonType; 4] = [BsonType::Int, BsonType::Long, BsonType::Double, BsonType::Decimal];

/// A number as JavaScript's `Number` makes it of a whole number or a double.
#[allow(clippy::cast_precision_loss, reason = "Number(bigint) rounds as this does")]
fn number_value(number: Numeric) -> f64 {
    match number {
        Numeric::Whole(whole) => whole as f64,
        Numeric::Double(double) => double,
    }
}

fn types_named(written: &Json) -> Result<Vec<BsonType>, FilterRefusal> {
    if let Json::String(name) = written {
        if name == "number" {
            return Ok(NUMBER_TYPES.to_vec());
        }
        if let Some((type_, _)) = TYPE_NUMBERS.iter().find(|(type_, _)| type_.as_str() == name) {
            return Ok(vec![*type_]);
        }
    }
    // A number whose text is not one is refused as an unknown type.
    let number = numeric_of(Some(written)).ok().flatten();
    let value = number.map(number_value);
    let named: Vec<BsonType> =
        TYPE_NUMBERS.iter().filter(|(_, number)| Some(*number) == value).map(|(type_, _)| *type_).collect();
    if named.is_empty() {
        let shown = value.map_or_else(|| json_text(written), js_number_text);
        return refuse_filter(&text::unknown_type(&shown));
    }
    Ok(named)
}

/// `$type`: a name, a number or `"number"`, or a list of them; a value matches by its exact type.
///
/// # Errors
/// The refusal of the filter for a type MongoDB does not have, or none.
pub fn type_test(operand: &Json) -> Result<ValueTest, FilterRefusal> {
    let operands = match operand {
        Json::Array(items) => items.iter().collect::<Vec<_>>(),
        _ => vec![operand],
    };
    let mut wanted = Vec::new();
    for each in operands {
        wanted.extend(types_named(each)?);
    }
    if wanted.is_empty() {
        return refuse_filter(text::NO_TYPE);
    }
    Ok(Box::new(move |value| Ok(type_of(value).is_some_and(|type_| wanted.contains(&type_)))))
}

/// A double truncated to a whole number, when it fits.
fn truncated(value: f64) -> Option<i128> {
    let whole = value.trunc();
    #[allow(clippy::cast_possible_truncation, reason = "a whole double below 2¹²⁷")]
    let fits = (whole.abs() < 170_141_183_460_469_231_731_687_303_715_884_105_728.0).then_some(whole as i128);
    fits
}

/// A whole number of an operand of `$mod`, truncated; the refusal of `$mod` for anything else.
fn whole_operand(written: Option<&Json>) -> Result<i128, FilterRefusal> {
    match numeric_of(written).ok().flatten() {
        Some(Numeric::Whole(whole)) => Ok(whole),
        Some(Numeric::Double(double)) if double.is_finite() => match truncated(double) {
            Some(whole) => Ok(whole),
            None => refuse_filter(text::MOD),
        },
        _ => refuse_filter(text::MOD),
    }
}

/// `(first * second) % modulus`, without overflow: both below the modulus.
fn product_remainder(first: u128, second: u128, modulus: u128) -> u128 {
    let (mut total, mut doubled, mut rest) = (0u128, first, second);
    while rest > 0 {
        if rest & 1 == 1 {
            total = (total + doubled) % modulus;
        }
        doubled = (doubled << 1) % modulus;
        rest >>= 1;
    }
    total
}

/// The remainder of the integer part of a finite double by a divisor, with the sign of the double, exactly: the
/// double is its mantissa times a power of two.
fn double_remainder(value: f64, divisor: i128) -> i128 {
    if let Some(whole) = truncated(value) {
        return whole.wrapping_rem(divisor);
    }
    let bits = value.to_bits();
    let exponent = ((bits >> 52) & 0x7ff).saturating_sub(1075);
    let mantissa = u128::from(bits & ((1 << 52) - 1) | (1 << 52));
    let modulus = divisor.unsigned_abs();
    let power = (0..exponent).fold(1 % modulus, |remainder, _| (remainder << 1) % modulus);
    let remainder = i128::try_from(product_remainder(mantissa % modulus, power, modulus)).unwrap_or(0);
    if value < 0.0 { -remainder } else { remainder }
}

/// `$mod: [divisor, remainder]`, on the integer part of a number, the remainder with the sign of the value.
///
/// # Errors
/// The refusal of `$mod` for anything but two numbers, a divisor of 0.
pub fn mod_test(operand: &Json) -> Result<ValueTest, FilterRefusal> {
    let Json::Array(items) = operand else {
        return refuse_filter(text::MOD);
    };
    if items.len() != 2 {
        return refuse_filter(text::MOD);
    }
    let divisor = whole_operand(items.first())?;
    let remainder = whole_operand(items.get(1))?;
    if divisor == 0 {
        return refuse_filter(text::MOD_ZERO);
    }
    Ok(Box::new(move |value| {
        let found = match numeric_of(value)? {
            Some(Numeric::Whole(whole)) => whole.wrapping_rem(divisor),
            Some(Numeric::Double(double)) if double.is_finite() => double_remainder(double, divisor),
            _ => return Ok(false),
        };
        Ok(found == remainder)
    }))
}

/// The length `$size` wants: a whole number, not negative.
///
/// # Errors
/// The refusal of `$size` for anything else.
pub fn size_operand(operand: &Json) -> Result<usize, FilterRefusal> {
    let size = numeric_of(Some(operand)).ok().flatten().map_or(f64::NAN, number_value);
    if size.is_finite() && size.fract() == 0.0 && size >= 0.0 {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a whole number, not negative")]
        let size = size as usize;
        Ok(size)
    } else {
        refuse_filter(text::SIZE)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn takes_the_remainder_of_a_double_beyond_every_whole_number_exactly() {
        // 2¹³⁰ % 7: 2³ is 1 modulo 7, so 2¹³⁰ is 2¹ modulo 7.
        let test = mod_test(&json!([7, 2])).unwrap();
        assert!(test(Some(&json!({ "$numberDouble": "1.361129467683753853853498429727072845824e+39" }))).unwrap());
        let negative = mod_test(&json!([7, -2])).unwrap();
        assert!(negative(Some(&json!(-(2f64.powi(130))))).unwrap());
    }

    #[test]
    fn names_a_type_by_its_number_and_refuses_an_unknown_one() {
        let test = type_test(&json!([18, "string"])).unwrap();
        assert!(test(Some(&json!({ "$numberLong": "5" }))).unwrap());
        assert!(!test(None).unwrap());
        assert_eq!(type_test(&json!(99)).map(|_| ()).unwrap_err().message, "$type: unknown type 99.");
        assert_eq!(type_test(&json!([])).map(|_| ()).unwrap_err().message, text::NO_TYPE);
        assert_eq!(size_operand(&json!(-1)).unwrap_err().message, text::SIZE);
    }
}
