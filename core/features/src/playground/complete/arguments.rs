//! Ported from `src/features/playground/complete/arguments.ts`
//! The suggestions inside the arguments of a call on a collection or a cursor (`playground.autocomplete`): those of the
//! query bar for that argument, a filter, a projection, an update, a field name, an index key, a sort or a pipeline.
//! Until `query.autocomplete` exists, they are made with the suggestions of the pipeline editor
//! (`crate::aggregate::complete`), from the context of the argument. Ported from Mongoster's
//! `src/playground/context.ts` (`argumentKind`) and `src/shared/complete.ts` (`rootContext`, `UPDATE_OPS`).
//!
//! Offsets are in UTF-16 code units, as the editor counts them.

use super::receiver::CallAt;
use crate::aggregate::complete::contexts::{Place, child};
use crate::aggregate::complete::fields::FieldHint;
use crate::aggregate::complete::items::{ItemSource, KeyItem, Suggestion, key_items, ranked, value_items};
use crate::aggregate::complete::scan::{Frame, FrameState, FrameType, Scan, is_word_character, scan};
use crate::aggregate::complete::vocabulary::Word;
use datardo_shared::text_units::is_js_space;
use serde::{Deserialize, Serialize};

/// What the argument at the caret is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum ArgumentKind {
    Filter,
    Projection,
    Update,
    Field,
    Index,
    Sort,
    Pipeline,
    Stage,
}

/// The arguments of the methods of a collection, by their place.
fn collection_arguments(method: &str) -> Option<&'static [ArgumentKind]> {
    use ArgumentKind::{Field, Filter, Index, Pipeline, Projection, Update};
    Some(match method {
        "find" | "findOne" => &[Filter, Projection],
        "countDocuments" | "count" | "deleteOne" | "deleteMany" | "findOneAndDelete" | "replaceOne"
        | "findOneAndReplace" => &[Filter],
        "updateOne" | "updateMany" | "findOneAndUpdate" => &[Filter, Update],
        "distinct" => &[Field, Filter],
        "createIndex" => &[Index],
        "watch" => &[Pipeline],
        _ => return None,
    })
}

/// The first argument of the methods of a cursor that take one.
fn cursor_argument(method: &str) -> Option<ArgumentKind> {
    match method {
        "sort" => Some(ArgumentKind::Sort),
        "project" | "projection" => Some(ArgumentKind::Projection),
        "hint" => Some(ArgumentKind::Index),
        _ => None,
    }
}

/// What the argument at the caret is, for the call it is in; `None` where nothing is suggested.
#[must_use]
pub fn argument_kind(call: &CallAt, argument_text: &str) -> Option<ArgumentKind> {
    if call.cursor_of.is_some() {
        return if call.argument_index == 0 { cursor_argument(&call.method) } else { None };
    }
    if call.method == "aggregate" {
        // aggregate([…]) or aggregate({ $match }, { $group }, …).
        let list = argument_text.trim_start_matches(is_js_space).starts_with('[')
            || (call.argument_index == 0 && argument_text.trim_matches(is_js_space).is_empty());
        return Some(if list { ArgumentKind::Pipeline } else { ArgumentKind::Stage });
    }
    call.collection.as_ref()?;
    collection_arguments(&call.method)?.get(call.argument_index).copied()
}

/// What the value of an operator of an update holds: fields with values, or numbers.
#[derive(Clone, Copy)]
enum Holds {
    /// Fields with values, as in a projection.
    Values,
    /// Fields with numbers, as in a sort.
    Numbers,
}

const fn update_word(name: &'static str, note: &'static str, template: &'static str) -> Word {
    Word { name, note, template: Some(template) }
}

/// The operators of an update, each with its note and the template of its value.
const UPDATE_WORDS: &[Word] = &[
    update_word("$set", "set fields", "{ | }"),
    update_word("$unset", "remove fields", "{ |: \"\" }"),
    update_word("$inc", "increment", "{ |: 1 }"),
    update_word("$mul", "multiply", "{ | }"),
    update_word("$rename", "rename fields", "{ | }"),
    update_word("$min", "set if lower", "{ | }"),
    update_word("$max", "set if greater", "{ | }"),
    update_word("$currentDate", "set to the current date", "{ |: true }"),
    update_word("$setOnInsert", "set on upsert insert", "{ | }"),
    update_word("$push", "append to an array", "{ | }"),
    update_word("$addToSet", "add to an array if missing", "{ | }"),
    update_word("$pull", "remove matching elements", "{ | }"),
    update_word("$pullAll", "remove listed elements", "{ | }"),
    update_word("$pop", "remove first (-1) or last (1)", "{ |: 1 }"),
];

/// What the value of each operator of [`UPDATE_WORDS`] holds, in the same order.
const UPDATE_HOLDS: &[Holds] = &[
    Holds::Values,
    Holds::Values,
    Holds::Numbers,
    Holds::Numbers,
    Holds::Values,
    Holds::Values,
    Holds::Values,
    Holds::Values,
    Holds::Values,
    Holds::Values,
    Holds::Values,
    Holds::Values,
    Holds::Values,
    Holds::Numbers,
];

fn update_place() -> Place {
    Place::Options {
        keys: UPDATE_WORDS.iter().map(|word| word.name).collect(),
        children: UPDATE_WORDS
            .iter()
            .zip(UPDATE_HOLDS)
            .map(|(word, holds)| {
                (
                    word.name,
                    match holds {
                        Holds::Values => Place::Project,
                        Holds::Numbers => Place::Sort,
                    },
                )
            })
            .collect(),
        value: None,
        words: Some(UPDATE_WORDS),
    }
}

/// The context an argument of a kind starts in.
#[must_use]
pub fn argument_place(kind: ArgumentKind) -> Place {
    match kind {
        ArgumentKind::Filter => Place::Query { prefix: String::new(), element: None },
        ArgumentKind::Projection => Place::Project,
        ArgumentKind::Update => update_place(),
        ArgumentKind::Field => Place::FieldName { vector: false },
        ArgumentKind::Index | ArgumentKind::Sort => Place::Sort,
        ArgumentKind::Pipeline => Place::Pipeline,
        ArgumentKind::Stage => Place::Stage,
    }
}

/// The suggestions in an argument: what they replace and the list, best first.
#[derive(Clone, PartialEq, Eq, Debug, Serialize)]
pub struct ArgumentSuggestions {
    /// Where what they replace starts, in UTF-16 code units.
    pub from: usize,
    /// Where it ends.
    pub to: usize,
    /// What was typed.
    pub prefix: String,
    /// The suggestions, best first.
    pub items: Vec<Suggestion>,
}

/// The argument at the caret: where it starts, and what it is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Argument {
    /// Where it starts, in UTF-16 code units.
    pub start: usize,
    /// What it is.
    pub kind: ArgumentKind,
}

fn innermost(frames: &[Frame], root: &Place) -> Place {
    let mut place = root.clone();
    for pair in frames.windows(2) {
        let [parent, frame] = pair else { continue };
        if parent.type_ != FrameType::Call {
            let key = if parent.type_ == FrameType::Array { None } else { frame.key.as_deref() };
            place = child(&place, key);
        }
    }
    place
}

/// Values as items to rank, with no template.
fn as_items(suggestions: Vec<Suggestion>) -> Vec<KeyItem> {
    suggestions.into_iter().map(|suggestion| KeyItem { suggestion, template: None }).collect()
}

/// The items at the innermost container of the argument.
fn items_at(
    scanned: &Scan,
    root: &Place,
    source: ItemSource<'_>,
    colon_follows: bool,
    prefix: &str,
) -> Vec<Suggestion> {
    let Some(frame) = scanned.frames.last() else {
        return if scanned.done { Vec::new() } else { ranked(&as_items(value_items(root, source)), prefix, None) };
    };
    let place = innermost(&scanned.frames, root);
    match frame.type_ {
        FrameType::Call => Vec::new(),
        FrameType::Array => ranked(&as_items(value_items(&child(&place, None), source)), prefix, None),
        FrameType::Object => match frame.state {
            FrameState::Key => ranked(&key_items(&place, source), prefix, Some(colon_follows)),
            FrameState::Value => {
                ranked(&as_items(value_items(&child(&place, frame.current_key.as_deref()), source)), prefix, None)
            }
            FrameState::Colon | FrameState::After => Vec::new(),
        },
    }
}

/// The text of `units` between two offsets, as JavaScript's `slice` gives it.
fn slice(units: &[u16], from: usize, to: usize) -> String {
    let to = to.min(units.len());
    units.get(from.min(to)..to).map(String::from_utf16_lossy).unwrap_or_default()
}

/// The suggestions at `offset` in the argument that starts at `argument.start` of `text`, of the kind given, with the
/// fields of the collection; `None` where nothing applies (in a comment, after a value).
#[must_use]
pub fn argument_suggestions(
    text: &str,
    offset: usize,
    argument: Argument,
    fields: &[FieldHint],
) -> Option<ArgumentSuggestions> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let body = slice(&units, argument.start, offset);
    let body_length = body.encode_utf16().count();
    let scanned = scan(&body, body_length);
    if scanned.quote.as_deref().is_some_and(|quote| !matches!(quote, "\"" | "'" | "`")) {
        return None;
    }
    let body_units: Vec<u16> = body.encode_utf16().collect();
    let prefix = slice(&body_units, scanned.token_start, body_units.len());
    let first = body_units.get(scanned.token_start).copied();
    if scanned.quote.is_none() && first.is_some_and(|unit| !is_word_character(unit)) {
        return None;
    }
    let mut to = offset;
    while units.get(to).copied().is_some_and(is_word_character) {
        to += 1;
    }
    let quote_unit = scanned.quote.as_deref().and_then(|quote| quote.encode_utf16().next());
    if quote_unit.is_some() && units.get(to).copied() == quote_unit {
        to += 1;
    }
    let source = ItemSource { fields, search_indexes: &[], quote: scanned.quote.as_deref() };
    // `/^\s*:/`: a colon after the spaces.
    let after = slice(&units, to, units.len());
    let colon_follows = after.trim_start_matches(is_js_space).starts_with(':');
    let items = items_at(&scanned, &argument_place(argument.kind), source, colon_follows, &prefix);
    if items.is_empty() {
        return None;
    }
    Some(ArgumentSuggestions { from: argument.start + scanned.token_start, to, prefix, items })
}
