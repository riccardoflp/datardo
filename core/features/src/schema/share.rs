//! Ported from `src/features/schema/share.ts`
//! Feature: schema.share
//!
//! The percentage shown beside a presence, a type or a value: one decimal below 10, a whole number otherwise, and a
//! whole number from 99.95 and below 0.05, so that a share is never written `100.0%` or `0.0%`.

use datardo_shared::js;
use datardo_shared::js::js_number_text;

/// Feature: schema.share — `count` of `of` as a percentage followed by `%`; empty when `of` is 0.
#[must_use]
pub fn share(count: f64, of: f64) -> String {
    if of == 0.0 {
        return String::new();
    }
    let percent = (count / of) * 100.0;
    if percent >= 99.95 || percent < 0.05 {
        return format!("{}%", js_number_text(js::math_round(percent)));
    }
    let tenths = js::math_round(percent * 10.0) / 10.0;
    if tenths < 10.0 {
        format!("{}%", js::to_fixed(tenths, 1))
    } else {
        format!("{}%", js_number_text(js::math_round(percent)))
    }
}

#[cfg(test)]
mod tests {
    mod schema_share {
        use super::super::share;

        #[test]
        fn writes_i_of_i_as_j() {
            let cases: [(f64, f64, &str); 13] = [
                (4.0, 4.0, "100%"),
                (3.0, 4.0, "75%"),
                (1.0, 3.0, "33%"),
                (2.0, 3.0, "67%"),
                (1.0, 10.0, "10%"),
                (1.0, 40.0, "2.5%"),
                (3.0, 1000.0, "0.3%"),
                (99.0, 1000.0, "9.9%"),
                (1.0, 10_000.0, "0%"),
                (9999.0, 10_000.0, "100%"),
                (994.0, 1000.0, "99%"),
                (0.0, 4.0, "0%"),
                (1.0, 0.0, ""),
            ];
            for (count, of, written) in cases {
                assert_eq!(share(count, of), written, "{count} of {of}");
            }
        }

        #[test]
        fn never_writes_more_than_one_decimal_and_no_decimal_at_10_or_above() {
            for of in 1..=400_u32 {
                for count in 0..=of {
                    let written = share(f64::from(count), f64::from(of));
                    let number = written.strip_suffix('%').expect("ends with %");
                    let (whole, fraction) = number.split_once('.').unwrap_or((number, "0"));
                    assert!(!whole.is_empty() && whole.chars().all(|each| each.is_ascii_digit()), "{written}");
                    assert!(fraction.len() == 1 && fraction.chars().all(|each| each.is_ascii_digit()), "{written}");
                    if number.parse::<f64>().unwrap() >= 10.0 {
                        assert!(!written.contains('.'), "{written}");
                    }
                }
            }
        }

        /// A count of the analysis as the share takes it.
        #[allow(clippy::cast_precision_loss)]
        fn number(count: u64) -> f64 {
            count as f64
        }

        #[test]
        fn reads_100_for_995_of_1_000() {
            use crate::schema::analyze::{AnalyzeOptions, schema_summary};
            use crate::schema::testing::int;
            use serde_json::json;

            let documents: Vec<_> = (0..1000)
                .map(|index| if index < 995 { json!({ "a": int(index) }) } else { json!({ "b": int(1) }) })
                .collect();
            let summary = schema_summary(&documents, AnalyzeOptions::default());
            let a = &summary.fields[0];
            assert_eq!((a.name.as_str(), a.count, a.of), ("a", 995, 1000));
            assert_eq!(share(number(a.count), number(a.of)), "100%");
        }

        #[test]
        fn gives_the_types_of_a_field_their_shares_of_its_values_not_of_the_documents() {
            use crate::schema::analyze::{AnalyzeOptions, schema_summary};
            use crate::schema::testing::int;
            use serde_json::json;

            let documents = [json!({ "qty": int(2) }), json!({ "qty": { "$numberLong": "5" } }), json!({}), json!({})];
            let summary = schema_summary(&documents, AnalyzeOptions::default());
            let qty = &summary.fields[0];
            assert_eq!(share(number(qty.count), number(qty.of)), "50%");
            let shares: Vec<String> =
                qty.types.iter().map(|each| share(number(each.count), number(qty.count))).collect();
            assert_eq!(shares, ["50%", "50%"]);
        }
    }
}
