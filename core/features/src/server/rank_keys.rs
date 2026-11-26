//! Ported from `src/features/server/rank-keys.ts`
//! Feature: server.rank-keys
//!
//! Keeps, as keys are measured, the ones that take the most memory: the ranking `server.largest-keys` shows and grows.
//! The result does not depend on how the measured keys were split into batches, nor on their order, because the keys
//! are ordered by size and then by name, and only the first ones are kept.

use super::types::compare_bytes;
use datardo_shared::json::{Bytes, serialize_js_number};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::HashMap;

/// How many keys the ranking keeps (Datardo's choice).
pub const RANKED_KEYS_LIMIT: usize = 100;

/// A key of the ranking: its name as bytes and the bytes `MEMORY USAGE` answered.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct RankedKey {
    /// Its name.
    pub name: Bytes,
    /// The bytes it takes.
    #[serde(serialize_with = "serialize_js_number")]
    pub bytes: f64,
}

/// The ranking so far: the largest keys, and how many keys were examined, skipped (gone) and failed.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Ranking {
    /// The largest keys, the largest first.
    pub keys: Vec<RankedKey>,
    /// The keys measured.
    pub examined: u64,
    /// The keys gone before they were measured.
    pub skipped: u64,
    /// The keys that could not be measured.
    pub failed: u64,
}

/// What `MEMORY USAGE` answered for one key: a number of bytes, nil (the key is gone), or an error.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum MeasuredSize {
    /// The bytes it takes.
    Bytes(#[serde(serialize_with = "serialize_js_number")] f64),
    /// Nil: the key is gone (`null`).
    Gone,
    /// An error.
    Error {
        /// The server's message.
        error: String,
    },
}

/// A key just measured.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct MeasuredKey {
    /// Its name.
    pub name: Bytes,
    /// What `MEMORY USAGE` answered.
    pub size: MeasuredSize,
}

/// No key examined yet.
#[must_use]
pub fn empty_ranking() -> Ranking {
    Ranking::default()
}

/// The order of the ranking: the largest first; two keys of the same size by name, compared as bytes.
#[must_use]
pub fn compare_ranked(one: &RankedKey, other: &RankedKey) -> Ordering {
    let difference = other.bytes - one.bytes;
    if difference < 0.0 {
        Ordering::Less
    } else if difference > 0.0 {
        Ordering::Greater
    } else {
        compare_bytes(one.name.as_slice(), other.name.as_slice())
    }
}

/// Feature: server.rank-keys — the ranking after the keys just measured, at most `limit` keys
/// ([`RANKED_KEYS_LIMIT`] when the caller has no other).
#[must_use]
pub fn largest_keys(ranking: &Ranking, measured: &[MeasuredKey], limit: usize) -> Ranking {
    let mut by_name: HashMap<&[u8], RankedKey> =
        ranking.keys.iter().map(|key| (key.name.as_slice(), key.clone())).collect();
    let Ranking { mut examined, mut skipped, mut failed, .. } = *ranking;
    for key in measured {
        match &key.size {
            MeasuredSize::Gone => skipped += 1,
            MeasuredSize::Bytes(bytes) => {
                examined += 1;
                by_name.insert(key.name.as_slice(), RankedKey { name: key.name.clone(), bytes: *bytes });
            }
            MeasuredSize::Error { .. } => failed += 1,
        }
    }
    let mut keys: Vec<RankedKey> = by_name.into_values().collect();
    keys.sort_by(compare_ranked);
    keys.truncate(limit);
    Ranking { keys, examined, skipped, failed }
}

#[cfg(test)]
mod tests {
    mod server_rank_keys {
        use super::super::*;
        use crate::connection::testing::assert_match;
        use serde_json::json;

        fn measured(keys: &[(&str, MeasuredSize)]) -> Vec<MeasuredKey> {
            keys.iter().map(|(name, size)| MeasuredKey { name: (*name).into(), size: size.clone() }).collect()
        }

        fn names(ranking: &Ranking) -> Vec<String> {
            ranking
                .keys
                .iter()
                .map(|key| format!("{} {}", String::from_utf8_lossy(key.name.as_slice()), key.bytes))
                .collect()
        }

        fn ranking(keys: &[(&str, f64)], examined: u64) -> Ranking {
            Ranking {
                keys: keys.iter().map(|(name, size)| RankedKey { name: (*name).into(), bytes: *size }).collect(),
                examined,
                ..empty_ranking()
            }
        }

        fn size(bytes: f64) -> MeasuredSize {
            MeasuredSize::Bytes(bytes)
        }

        #[test]
        fn empty_with_a_100_b_300_c_200_gives_b_c_a_examined_3() {
            let after = largest_keys(
                &empty_ranking(),
                &measured(&[("a", size(100.0)), ("b", size(300.0)), ("c", size(200.0))]),
                3,
            );
            assert_eq!(names(&after), ["b 300", "c 200", "a 100"]);
            assert_eq!(after.examined, 3);
        }

        #[test]
        fn b_c_a_with_d_250_gives_b_d_c_examined_4() {
            let before = ranking(&[("b", 300.0), ("c", 200.0), ("a", 100.0)], 3);
            let after = largest_keys(&before, &measured(&[("d", size(250.0))]), 3);
            assert_eq!(names(&after), ["b 300", "d 250", "c 200"]);
            assert_eq!(after.examined, 4);
        }

        #[test]
        fn b_d_c_with_e_50_is_unchanged_examined_5() {
            let before = ranking(&[("b", 300.0), ("d", 250.0), ("c", 200.0)], 4);
            let after = largest_keys(&before, &measured(&[("e", size(50.0))]), 3);
            assert_eq!(names(&after), ["b 300", "d 250", "c 200"]);
            assert_eq!(after.examined, 5);
        }

        #[test]
        fn b_d_c_with_c_400_gives_c_400_b_d_examined_6() {
            let before = ranking(&[("b", 300.0), ("d", 250.0), ("c", 200.0)], 5);
            let after = largest_keys(&before, &measured(&[("c", size(400.0))]), 3);
            assert_eq!(names(&after), ["c 400", "b 300", "d 250"]);
            assert_eq!(after.examined, 6);
        }

        #[test]
        fn b_d_c_with_f_nil_and_g_an_error_is_unchanged_skipped_1_failed_1() {
            let before = ranking(&[("b", 300.0), ("d", 250.0), ("c", 200.0)], 6);
            let error = MeasuredSize::Error { error: "NOPERM No permissions to access a key".to_owned() };
            let after = largest_keys(&before, &measured(&[("f", MeasuredSize::Gone), ("g", error)]), 3);
            assert_eq!(names(&after), ["b 300", "d 250", "c 200"]);
            assert_match(&after, &json!({ "examined": 6, "skipped": 1, "failed": 1 }));
        }

        #[test]
        fn empty_with_z_y_x_w_all_100_gives_w_x_y_by_name_as_bytes_examined_4() {
            let after = largest_keys(
                &empty_ranking(),
                &measured(&[("z", size(100.0)), ("y", size(100.0)), ("x", size(100.0)), ("w", size(100.0))]),
                3,
            );
            assert_eq!(names(&after), ["w 100", "x 100", "y 100"]);
            assert_eq!(after.examined, 4);
        }

        #[test]
        fn keys_1_000_in_one_batch_in_ten_batches_and_in_reverse_order_give_the_same_100_keys_in_the_same_order() {
            let keys: Vec<MeasuredKey> = (0..1000_u32)
                .map(|index| MeasuredKey {
                    name: format!("key:{index}").as_str().into(),
                    size: size(f64::from((index * 7919) % 613) * 8.0),
                })
                .collect();
            let once = largest_keys(&empty_ranking(), &keys, RANKED_KEYS_LIMIT);
            let mut tens = empty_ranking();
            for batch in keys.chunks(100) {
                tens = largest_keys(&tens, batch, RANKED_KEYS_LIMIT);
            }
            let reversed: Vec<MeasuredKey> = keys.iter().rev().cloned().collect();
            let reversed = largest_keys(&empty_ranking(), &reversed, RANKED_KEYS_LIMIT);
            assert_eq!(once.keys.len(), 100);
            assert_eq!(names(&tens), names(&once));
            assert_eq!(names(&reversed), names(&once));
        }

        #[test]
        fn never_holds_two_keys_with_the_same_name() {
            let first =
                largest_keys(&empty_ranking(), &measured(&[("a", size(10.0)), ("b", size(20.0))]), RANKED_KEYS_LIMIT);
            let twice = largest_keys(&first, &measured(&[("a", size(30.0)), ("a", size(5.0))]), RANKED_KEYS_LIMIT);
            assert_eq!(names(&twice), ["b 20", "a 5"]);
        }

        #[test]
        fn a_measured_key_is_the_json_of_the_window() {
            let keys = measured(&[
                ("a", size(3.0)),
                ("b", MeasuredSize::Gone),
                ("c", MeasuredSize::Error { error: "E".to_owned() }),
            ]);
            let json = serde_json::to_value(&keys).unwrap();
            assert_eq!(json[0]["size"], json!(3));
            assert_eq!(json[1]["size"], json!(null));
            assert_eq!(json[2]["size"], json!({ "error": "E" }));
            let back: Vec<MeasuredKey> = serde_json::from_value(json).unwrap();
            assert_eq!(back, keys);
        }
    }
}
