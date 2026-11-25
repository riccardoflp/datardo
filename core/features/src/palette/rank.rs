//! Ported from `src/features/palette/rank.ts`
//! Feature: palette.rank. Gives every candidate a score for the text typed, and orders the list by it. The rules are
//! exact, so that the same text always gives the same list: a candidate one of whose terms matches nothing is never
//! listed, and typing one more character at the end of the last term never adds a candidate.

use crate::js_like::{folded_character, is_decimal_digit};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::BTreeSet;

/// What a candidate brings to the ranking: its name, its context and three facts.
pub trait Rankable {
    /// Its name.
    fn name(&self) -> &str;
    /// Its context.
    fn context(&self) -> &str;
    /// Whether it is open in a tab.
    fn open(&self) -> bool;
    /// Whether it is among the recent places (`palette.recent`).
    fn recent(&self) -> bool;
    /// Whether it belongs to the current connection.
    fn current(&self) -> bool;
}

/// A part of a name: from `start`, `length` characters (code points), that matched a term.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct MatchedLetters {
    /// The first character.
    pub start: usize,
    /// How many characters.
    pub length: usize,
}

/// A candidate that matched, with its score and the letters of its name to write in bold, in order.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Ranked<T> {
    /// The candidate.
    pub candidate: T,
    /// Its score.
    pub score: u32,
    /// The letters in bold.
    pub bold: Vec<MatchedLetters>,
}

/// How one term matches: its score and the letters in bold.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct TermScore {
    /// The score.
    pub score: u32,
    /// The letters in bold.
    pub bold: Vec<MatchedLetters>,
}

/// How many candidates are listed at most (Datardo's choice).
pub const MOST_RANKED: usize = 50;

/// The score of each way a term matches (Datardo's choices).
pub mod scores {
    /// The term is the name.
    pub const SAME: u32 = 100;
    /// The name starts with it.
    pub const STARTS: u32 = 90;
    /// A word of the name starts with it.
    pub const WORD_START: u32 = 80;
    /// The name holds it.
    pub const ANYWHERE: u32 = 70;
    /// Its letters start words of the name, in order.
    pub const WORD_LETTERS: u32 = 50;
    /// Its letters are in the name, in order.
    pub const LETTERS: u32 = 30;
    /// The context holds it.
    pub const CONTEXT: u32 = 10;
    /// The candidate is open in a tab.
    pub const OPEN: u32 = 15;
    /// It is recent.
    pub const RECENT: u32 = 10;
    /// It belongs to the current connection.
    pub const CURRENT: u32 = 5;
}

/// A text compared without case and accents, as one folded character for each character of the text.
fn folded_characters(text: &str) -> Vec<String> {
    text.chars().map(folded_character).collect()
}

/// The text folded, for comparing.
#[must_use]
pub fn folded_text(text: &str) -> String {
    folded_characters(text).concat()
}

fn is_lower(character: char) -> bool {
    let text = character.to_string();
    character.to_uppercase().collect::<String>() != text && character.to_lowercase().collect::<String>() == text
}

fn is_upper(character: char) -> bool {
    let text = character.to_string();
    character.to_lowercase().collect::<String>() != text && character.to_uppercase().collect::<String>() == text
}

fn is_word_separator(character: char) -> bool {
    matches!(character, ' ' | '.' | '_' | '-' | ':' | '/')
}

/// The word starts of a name: its first character, one after a separator, an upper case after a lower case or digit.
#[must_use]
pub fn word_starts(name: &str) -> BTreeSet<usize> {
    let characters: Vec<char> = name.chars().collect();
    characters
        .iter()
        .enumerate()
        .filter(|(index, character)| match index.checked_sub(1).and_then(|before| characters.get(before)) {
            None => true,
            Some(before) => {
                is_word_separator(*before)
                    || (is_upper(**character) && (is_lower(*before) || is_decimal_digit(*before)))
            }
        })
        .map(|(index, _)| index)
        .collect()
}

/// Where a sequence of folded characters holds another, from `from`; `None` when it does not.
fn index_of(haystack: &[String], needle: &[String], from: usize) -> Option<usize> {
    (from..=haystack.len().checked_sub(needle.len())?)
        .find(|start| haystack.get(*start..start + needle.len()) == Some(needle))
}

/// The letters of the term found in the name in order, the first at one of `firsts` and each in `allowed`.
fn letters_in_order(
    name: &[String],
    term: &[String],
    firsts: &BTreeSet<usize>,
    allowed: impl Fn(usize) -> bool,
) -> Option<Vec<usize>> {
    for first in firsts {
        if name.get(*first) != term.first() {
            continue;
        }
        let mut found = vec![*first];
        let mut at = first + 1;
        for character in term.iter().skip(1) {
            while at < name.len() && !(name.get(at) == Some(character) && allowed(at)) {
                at += 1;
            }
            if at >= name.len() {
                break;
            }
            found.push(at);
            at += 1;
        }
        if found.len() == term.len() {
            return Some(found);
        }
    }
    None
}

/// The letters of a set of positions, as runs of neighbors.
fn runs(positions: &[usize]) -> Vec<MatchedLetters> {
    let mut result: Vec<MatchedLetters> = Vec::new();
    for position in positions {
        match result.last_mut() {
            Some(last) if last.start + last.length == *position => last.length += 1,
            _ => result.push(MatchedLetters { start: *position, length: 1 }),
        }
    }
    result
}

/// How one term matches a name and a context: its score and the letters in bold, or `None` when it does not.
#[must_use]
pub fn score_term(term: &str, name: &str, context: &str) -> Option<TermScore> {
    let wanted = folded_characters(term);
    let letters = folded_characters(name);
    if wanted.is_empty() {
        return None;
    }
    let bold_at = |start: usize| vec![MatchedLetters { start, length: wanted.len() }];
    if wanted.concat() == letters.concat() {
        return Some(TermScore { score: scores::SAME, bold: vec![MatchedLetters { start: 0, length: letters.len() }] });
    }
    let anywhere = index_of(&letters, &wanted, 0);
    if anywhere == Some(0) {
        return Some(TermScore { score: scores::STARTS, bold: bold_at(0) });
    }
    let starts = word_starts(name);
    let mut at = anywhere;
    while let Some(found) = at {
        if starts.contains(&found) {
            return Some(TermScore { score: scores::WORD_START, bold: bold_at(found) });
        }
        at = index_of(&letters, &wanted, found + 1);
    }
    if let Some(anywhere) = anywhere {
        return Some(TermScore { score: scores::ANYWHERE, bold: bold_at(anywhere) });
    }
    letters_score(&letters, &wanted, &starts).or_else(|| context_score(&wanted, context))
}

fn letters_score(letters: &[String], wanted: &[String], starts: &BTreeSet<usize>) -> Option<TermScore> {
    if let Some(on_word_starts) = letters_in_order(letters, wanted, starts, |index| starts.contains(&index)) {
        return Some(TermScore { score: scores::WORD_LETTERS, bold: runs(&on_word_starts) });
    }
    letters_in_order(letters, wanted, starts, |_| true)
        .map(|in_order| TermScore { score: scores::LETTERS, bold: runs(&in_order) })
}

fn context_score(wanted: &[String], context: &str) -> Option<TermScore> {
    index_of(&folded_characters(context), wanted, 0).map(|_| TermScore { score: scores::CONTEXT, bold: Vec::new() })
}

/// Compares two texts character by character, without regard to case, as JavaScript compares strings (by UTF-16
/// code units).
fn compare_text(one: &str, other: &str) -> Ordering {
    folded_text(one).encode_utf16().cmp(folded_text(other).encode_utf16())
}

/// The order of rule 5: the higher score, the shorter name, the name, the context.
fn compare_ranked<T: Rankable>(one: &Ranked<T>, other: &Ranked<T>) -> Ordering {
    other
        .score
        .cmp(&one.score)
        .then_with(|| one.candidate.name().chars().count().cmp(&other.candidate.name().chars().count()))
        .then_with(|| compare_text(one.candidate.name(), other.candidate.name()))
        .then_with(|| compare_text(one.candidate.context(), other.candidate.context()))
}

/// One candidate against every term; `None` when a term matches nothing.
fn rank_one<T: Rankable + Clone>(terms: &[&str], candidate: &T) -> Option<Ranked<T>> {
    let mut score = 0;
    let mut bold: Vec<MatchedLetters> = Vec::new();
    for term in terms {
        let matched = score_term(term, candidate.name(), candidate.context())?;
        score += matched.score;
        bold.extend(matched.bold);
    }
    score += if candidate.open() { scores::OPEN } else { 0 } + if candidate.recent() { scores::RECENT } else { 0 };
    score += if candidate.current() { scores::CURRENT } else { 0 };
    bold.sort_by_key(|letters| letters.start);
    Some(Ranked { candidate: candidate.clone(), score, bold })
}

/// The candidates that match every term, in order, at most [`MOST_RANKED`].
#[must_use]
pub fn rank<T: Rankable + Clone>(terms: &[String], candidates: &[T]) -> Vec<Ranked<T>> {
    let kept: Vec<&str> = terms.iter().map(String::as_str).filter(|term| !term.is_empty()).collect();
    if kept.is_empty() {
        return Vec::new();
    }
    let mut ranked: Vec<Ranked<T>> = candidates.iter().filter_map(|candidate| rank_one(&kept, candidate)).collect();
    ranked.sort_by(compare_ranked);
    ranked.truncate(MOST_RANKED);
    ranked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, PartialEq, Debug)]
    struct Named {
        label: String,
        name: String,
        context: String,
        open: bool,
        recent: bool,
        current: bool,
    }

    impl Rankable for Named {
        fn name(&self) -> &str {
            &self.name
        }
        fn context(&self) -> &str {
            &self.context
        }
        fn open(&self) -> bool {
            self.open
        }
        fn recent(&self) -> bool {
            self.recent
        }
        fn current(&self) -> bool {
            self.current
        }
    }

    fn candidate(label: &str, name: &str, context: &str, current: bool) -> Named {
        Named {
            label: label.to_owned(),
            name: name.to_owned(),
            context: context.to_owned(),
            open: false,
            recent: false,
            current,
        }
    }

    /// The candidates of the card's worked examples, orders of shop open and recent when asked.
    fn candidates(orders_of_shop_open_and_recent: bool) -> Vec<Named> {
        let mut orders = candidate("orders of shop", "orders", "Local / shop", true);
        orders.open = orders_of_shop_open_and_recent;
        orders.recent = orders_of_shop_open_and_recent;
        vec![
            orders,
            candidate("order_items", "order_items", "Local / shop", true),
            candidate("users", "users", "Local / shop", true),
            candidate("userOrders", "userOrders", "Local / shop", true),
            candidate("orders of crm", "orders", "Local / crm", true),
            candidate("Monitor", "Monitor", "Local", true),
            candidate("Zoom in", "Zoom in", "", false),
            candidate("Zoom out", "Zoom out", "", false),
            candidate("Reset zoom", "Reset zoom", "", false),
        ]
    }

    fn terms(typed: &str) -> Vec<String> {
        typed.split(' ').filter(|term| !term.is_empty()).map(str::to_owned).collect()
    }

    fn ranked_in(typed: &str, list: &[Named]) -> Vec<(String, u32)> {
        rank(&terms(typed), list).into_iter().map(|each| (each.candidate.label, each.score)).collect()
    }

    fn ranked(typed: &str) -> Vec<(String, u32)> {
        ranked_in(typed, &candidates(true))
    }

    fn list(rows: &[(&str, u32)]) -> Vec<(String, u32)> {
        rows.iter().map(|(label, score)| ((*label).to_owned(), *score)).collect()
    }

    mod palette_rank {
        use super::*;

        #[test]
        fn each_worked_example_gives_exactly_that_list_in_that_order() {
            assert_eq!(
                ranked("ord"),
                list(&[("orders of shop", 120), ("orders of crm", 95), ("order_items", 95), ("userOrders", 85)])
            );
            assert_eq!(ranked("oi"), list(&[("order_items", 55)]));
            assert_eq!(ranked("us ord"), list(&[("userOrders", 175)]));
            assert_eq!(ranked("crm ord"), list(&[("orders of crm", 105)]));
            assert_eq!(ranked("usr"), list(&[("users", 35), ("userOrders", 35)]));
            assert_eq!(ranked("users"), list(&[("users", 105), ("userOrders", 35)]));
            assert_eq!(ranked("mon"), list(&[("Monitor", 95)]));
            let commands: Vec<Named> = candidates(true).into_iter().filter(|each| each.context.is_empty()).collect();
            assert_eq!(ranked_in("zoom", &commands), list(&[("Zoom in", 90), ("Zoom out", 90), ("Reset zoom", 80)]));
        }

        #[test]
        fn ord_in_capitals_gives_the_same_list_as_ord() {
            assert_eq!(ranked("ORD"), ranked("ord"));
        }

        #[test]
        fn with_orders_of_crm_open_instead_of_orders_of_shop_and_neither_recent_ord_lists_crm_first() {
            let list_of: Vec<Named> = candidates(false)
                .into_iter()
                .map(|mut each| {
                    each.open = each.open || each.label == "orders of crm";
                    each
                })
                .collect();
            assert_eq!(ranked_in("ord", &list_of)[..2], list(&[("orders of crm", 110), ("orders of shop", 95)])[..]);
        }

        #[test]
        fn ordx_lists_nothing_and_no_text_that_starts_with_ordx_lists_anything_that_ordx_did_not() {
            assert_eq!(ranked("ordx"), Vec::new());
            for longer in ["ordxy", "ordx ", "ordx1"] {
                assert_eq!(ranked(longer), Vec::new());
            }
        }

        #[test]
        fn with_300_collections_whose_names_start_with_log_log_lists_50_rows() {
            let logs: Vec<Named> = (0..300)
                .map(|index| candidate(&format!("log_{index}"), &format!("log_{index}"), "Local / logs", false))
                .collect();
            assert_eq!(rank(&terms("log"), &logs).len(), 50);
        }

        #[test]
        fn in_the_row_of_order_items_for_oi_the_letters_in_bold_are_the_o_of_order_and_the_i_of_items() {
            let found = rank(&terms("oi"), &candidates(true));
            assert_eq!(
                found.first().map(|each| each.bold.clone()),
                Some(vec![MatchedLetters { start: 0, length: 1 }, MatchedLetters { start: 6, length: 1 }])
            );
        }

        #[test]
        fn cafe_finds_cafe_with_an_accent_and_accents_and_case_are_left_out_of_the_comparison() {
            assert_eq!(rank(&terms("cafe"), &[candidate("café", "Café", "", false)]).len(), 1);
        }
    }
}
