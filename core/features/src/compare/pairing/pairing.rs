//! Ported from `src/features/compare/pairing/pairing.ts`
//! The pairing of `compare.read`, as a worker runs it while the documents of the two sides stream in: the left side
//! is read first and only its `_id`s and the SHA-1 of their `compare.equality` text are kept; each document of the
//! right side is then looked up by `_id`. The state is the worker's own: [`add_left`] and [`add_right`] change it in
//! place and return how the read stands, so that 1,000,000 documents a side take memory proportional to their number
//! (QA11).
//!
//! The interface of the worker:
//! - [`start_pairing`] makes the state of one comparison;
//! - [`add_left`] for each batch of the left side's `find`, then [`add_right`] for each batch of the right side's;
//!   each returns [`PairingStep::Going`] (the text for `runner.progress`, sent at most every 200 ms) or the refusal
//!   `compare.read/too-many`, after which the read stops;
//! - [`finish_pairing`] once the right side has ended gives the [`CompareResult`] the page shows.
//!
//! A comparison that is cancelled or replaced is dropped by its worker: nothing of it reaches the page.

use super::super::equality::{comparable, ignored_paths};
use super::super::text;
use super::super::types::{
    CompareCounts, CompareResult, ComparisonOptions, Difference, DifferenceKind, EqualityOptions, MOST_DOCUMENTS,
    SideInfo, id_key, id_of_document,
};
use super::sha1::sha1;
use datardo_shared::ids::RefusalCode;
use datardo_shared::json::Json;
use datardo_shared::text_units::group_thousands;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// What a comparison is of.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct PairingInput {
    /// The options as the page shows them.
    pub options: ComparisonOptions,
    /// The left side.
    pub left: SideInfo,
    /// The right side.
    pub right: SideInfo,
}

/// How many documents of each side have been read.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct ReadCounts {
    /// Of the left side.
    pub left: u64,
    /// Of the right side.
    pub right: u64,
}

/// The left side's `_id` keys and the hashes of their documents, in the order they were read, as a `Map` of
/// JavaScript keeps them: a key read again keeps its place, a key deleted is gone.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
struct LeftHashes {
    /// By key: its place in `order` and its hash.
    by_key: HashMap<String, (usize, String)>,
    /// The keys in the order they were first set.
    order: Vec<String>,
}

impl LeftHashes {
    fn set(&mut self, key: String, hash: String) {
        if let Some(entry) = self.by_key.get_mut(&key) {
            entry.1 = hash;
            return;
        }
        self.by_key.insert(key.clone(), (self.order.len(), hash));
        self.order.push(key);
    }

    fn take(&mut self, key: &str) -> Option<String> {
        self.by_key.remove(key).map(|(_, hash)| hash)
    }

    fn entries(&self) -> impl Iterator<Item = (&String, &String)> {
        self.order
            .iter()
            .enumerate()
            .filter_map(|(place, key)| self.by_key.get(key).filter(|(at, _)| *at == place).map(|(_, hash)| (key, hash)))
    }
}

/// The state of one comparison while its documents are read.
#[derive(Clone, PartialEq, Debug)]
pub struct Pairing {
    /// What the comparison is of.
    pub input: PairingInput,
    /// What makes two documents equal.
    pub equality: EqualityOptions,
    /// The left side's `_id` keys and the hashes of their documents; emptied as the right side finds them.
    left: LeftHashes,
    /// The differences met on the right side, in its order: different, or only on the right.
    pub right: Vec<Difference>,
    /// The documents read of each side.
    pub read: ReadCounts,
    /// The counts so far: `only_left` stays 0 until [`finish_pairing`].
    pub counts: CompareCounts,
}

impl Pairing {
    /// The left side's `_id` keys and the hashes of their documents not yet found on the right, in their order.
    #[must_use]
    pub fn left_entries(&self) -> Vec<(String, String)> {
        self.left.entries().map(|(key, hash)| (key.clone(), hash.clone())).collect()
    }
}

/// How the read of a batch went: it goes on, with the text of the progress, or the refusal that stops it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum PairingStep {
    /// The read goes on.
    Going {
        /// The text for `runner.progress`.
        progress: String,
    },
    /// The refusal `compare.read/too-many`.
    Refuse {
        /// Its code.
        code: RefusalCode,
        /// Its message.
        message: String,
    },
}

/// The equality options of what the page shows.
#[must_use]
pub fn equality_of(options: &ComparisonOptions) -> EqualityOptions {
    EqualityOptions {
        ignore: ignored_paths(&options.ignore),
        ignore_order: options.ignore_order,
        numbers_by_value: options.numbers_by_value,
    }
}

/// The state of a comparison before anything is read.
#[must_use]
pub fn start_pairing(input: PairingInput) -> Pairing {
    let equality = equality_of(&input.options);
    Pairing {
        input,
        equality,
        left: LeftHashes::default(),
        right: Vec::new(),
        read: ReadCounts::default(),
        counts: CompareCounts::default(),
    }
}

fn hash_of(document: &Json, options: &EqualityOptions) -> String {
    sha1(&comparable(document, options))
}

fn too_many(side: &SideInfo) -> PairingStep {
    PairingStep::Refuse {
        code: RefusalCode::from("compare.read/too-many"),
        message: text::read::too_many(&side.side.collection),
    }
}

#[allow(clippy::cast_precision_loss, reason = "a count of documents is far below 2^53")]
fn thousands(count: u64) -> String {
    group_thousands(count as f64)
}

/// Takes a batch of the left side.
pub fn add_left(pairing: &mut Pairing, documents: &[Json]) -> PairingStep {
    for document in documents {
        pairing.read.left += 1;
        if pairing.read.left > MOST_DOCUMENTS {
            return too_many(&pairing.input.left);
        }
        let hash = hash_of(document, &pairing.equality);
        pairing.left.set(id_key(&id_of_document(document)), hash);
    }
    PairingStep::Going { progress: text::read::reading_left(&thousands(pairing.read.left)) }
}

/// Takes a batch of the right side, after the whole left side.
pub fn add_right(pairing: &mut Pairing, documents: &[Json]) -> PairingStep {
    for document in documents {
        pairing.read.right += 1;
        if pairing.read.right > MOST_DOCUMENTS {
            return too_many(&pairing.input.right);
        }
        let id = id_of_document(document);
        let Some(hash) = pairing.left.take(&id_key(&id)) else {
            pairing.counts.only_right += 1;
            pairing.right.push(Difference { id, kind: DifferenceKind::OnlyRight });
            continue;
        };
        if hash == hash_of(document, &pairing.equality) {
            pairing.counts.identical += 1;
        } else {
            pairing.counts.different += 1;
            pairing.right.push(Difference { id, kind: DifferenceKind::Different });
        }
    }
    PairingStep::Going {
        progress: text::read::comparing(&thousands(pairing.read.right), &thousands(pairing.read.left)),
    }
}

/// What the comparison found, once both sides were read.
#[must_use]
pub fn finish_pairing(pairing: &Pairing) -> CompareResult {
    let only_left: Vec<Difference> = pairing
        .left
        .entries()
        .map(|(key, _)| Difference {
            id: serde_json::from_str(key).unwrap_or(Json::Null),
            kind: DifferenceKind::OnlyLeft,
        })
        .collect();
    let counts = CompareCounts { only_left: only_left.len() as u64, ..pairing.counts };
    CompareResult {
        counts,
        differences: pairing.right.iter().cloned().chain(only_left).collect(),
        filtered: !datardo_shared::text_units::js_trim(&pairing.input.options.filter).is_empty(),
    }
}
