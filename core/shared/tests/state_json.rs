//! The app's state writes the JSON the TypeScript state writes, and reduces the same events into the same state.
//!
//! The fixtures were written by TypeScript (`src/shared/state`): `initial-state.json` is `initialState`;
//! `state-scenario.json` is a scenario of events that touches every event of every part, each with the part of the
//! state it changed as TypeScript's `reduce` left it, and the whole state at the end. Bytes and bigints are in the
//! bridge's tagged form.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use datardo_shared::json::Json;
use datardo_shared::state::{AppEvent, AppState, initial_state, reduce};

fn fixture(text: &str) -> Json {
    serde_json::from_str(text).expect("the fixture is JSON")
}

/// The first place where two values differ, the order of the keys of objects included, or none.
fn difference(path: &str, rust: &Json, typescript: &Json) -> Option<String> {
    match (rust, typescript) {
        (Json::Object(rust), Json::Object(typescript)) => {
            let rust_keys: Vec<&String> = rust.keys().collect();
            let typescript_keys: Vec<&String> = typescript.keys().collect();
            let mut sorted_rust = rust_keys.clone();
            let mut sorted_typescript = typescript_keys.clone();
            sorted_rust.sort();
            sorted_typescript.sort();
            if sorted_rust != sorted_typescript {
                return Some(format!("{path}: keys {rust_keys:?} in Rust, {typescript_keys:?} in TypeScript"));
            }
            for (key, value) in rust {
                if let Some(found) = difference(&format!("{path}.{key}"), value, &typescript[key]) {
                    return Some(found);
                }
            }
            None
        }
        (Json::Array(rust), Json::Array(typescript)) => {
            if rust.len() != typescript.len() {
                return Some(format!("{path}: {} items in Rust, {} in TypeScript", rust.len(), typescript.len()));
            }
            rust.iter()
                .zip(typescript)
                .enumerate()
                .find_map(|(index, (rust, typescript))| difference(&format!("{path}[{index}]"), rust, typescript))
        }
        _ => (rust != typescript).then(|| format!("{path}: {rust} in Rust, {typescript} in TypeScript")),
    }
}

/// The keys of the objects that are records (`Readonly<Record<string, T>>`), in the same order as in TypeScript.
fn record_order(path: &str, rust: &Json, typescript: &Json, records: &[&str]) -> Option<String> {
    match (rust, typescript) {
        (Json::Object(rust), Json::Object(typescript)) => {
            if records.iter().any(|record| path.ends_with(record)) {
                let rust_keys: Vec<&String> = rust.keys().collect();
                let typescript_keys: Vec<&String> = typescript.keys().collect();
                if rust_keys != typescript_keys {
                    return Some(format!("{path}: {rust_keys:?} in Rust, {typescript_keys:?} in TypeScript"));
                }
            }
            rust.iter().find_map(|(key, value)| {
                typescript.get(key).and_then(|other| record_order(&format!("{path}.{key}"), value, other, records))
            })
        }
        (Json::Array(rust), Json::Array(typescript)) => rust
            .iter()
            .zip(typescript)
            .enumerate()
            .find_map(|(index, (rust, other))| record_order(&format!("{path}[{index}]"), rust, other, records)),
        _ => None,
    }
}

/// The records of the state, by the end of their path.
const RECORDS: &[&str] = &[
    ".settings.stored",
    ".runner.remembered",
    ".nav.pins",
    ".connections.live",
    ".oplog.lastErrors",
    ".oplog.warnedAt",
    ".table.columns",
    ".layout.widths",
    ".memory.choices",
    "$.playgrounds",
    "$.consoles",
    ".savedQuery.loads",
    ".savedQuery.revisions",
    "$.watch",
    "$.pubsubPages",
    ".search.tabs",
    ".relation.diagrams",
    ".tasks.states",
    ".tasks.running",
    ".schema.samples",
    ".schema.filters",
];

#[test]
fn the_initial_state_is_typescripts_initial_state() {
    let typescript = fixture(include_str!("fixtures/initial-state.json"));
    let rust = serde_json::to_value(initial_state()).unwrap();
    assert_eq!(difference("$", &rust, &typescript), None);
    assert_eq!(rust, typescript);
    let read: AppState = serde_json::from_value(typescript).unwrap();
    assert_eq!(read, initial_state());
}

#[test]
fn every_event_of_the_scenario_crosses_and_reduces_as_in_typescript() {
    let scenario = fixture(include_str!("fixtures/state-scenario.json"));
    let steps = scenario["steps"].as_array().unwrap();
    let mut state = initial_state();
    for (index, step) in steps.iter().enumerate() {
        let written = &step["event"];
        let event: AppEvent = serde_json::from_value(written.clone())
            .unwrap_or_else(|error| panic!("step {index}: the event {written} is not read: {error}"));
        let again = serde_json::to_value(&event).unwrap();
        assert_eq!(difference("event", &again, written), None, "step {index}: the event {written} is not written back");
        state = reduce(state, &event);
        let part = step["part"].as_str().unwrap();
        let rust = serde_json::to_value(&state).unwrap()[part].clone();
        let typescript = &step["state"];
        assert_eq!(difference(&format!("$.{part}"), &rust, typescript), None, "step {index}: after {written}");
        assert_eq!(
            record_order(&format!("$.{part}"), &rust, typescript, RECORDS),
            None,
            "step {index}: the order of a record after {written}"
        );
    }
    let typescript = &scenario["final"];
    let rust = serde_json::to_value(&state).unwrap();
    assert_eq!(difference("$", &rust, typescript), None);
    assert_eq!(record_order("$", &rust, typescript, RECORDS), None);
    let read: AppState = serde_json::from_value(typescript.clone()).unwrap();
    assert_eq!(read, state);
}
