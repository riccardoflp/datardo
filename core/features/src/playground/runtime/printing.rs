//! Ported from `src/features/playground/runtime/printing.ts`
//! What `print`, `printjson` and the methods of `console` write (`playground.runtime`): one line per call, strings as
//! they are, anything else in mongosh syntax, on one line for `print` and on several for `printjson` and `dir`. The
//! process of a run turns each argument into a [`Printed`] (its value as canonical Extended JSON) and sends the line
//! this module writes. Ported from Mongoster's `display` (`src/playground/shell.ts`).

use crate::aggregate::mongosh::format::{Layout, PRETTY_WIDTH, formatted_value};
use crate::playground::text;
use datardo_shared::json::Json;
use serde::{Deserialize, Serialize};

/// An argument of a call that prints, as the process gives it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Printed {
    /// A string, as it is.
    String {
        /// The string.
        text: String,
    },
    /// A value, as canonical Extended JSON.
    Value {
        /// The value.
        value: Json,
    },
    /// A cursor.
    Cursor,
    /// The connection.
    Mongo,
    /// A function.
    Function {
        /// Its name; empty for an anonymous one.
        name: String,
    },
    /// A value that cannot be BSON (a cycle): the text JavaScript gives it.
    Text {
        /// The text.
        text: String,
    },
}

/// How a call prints its values: `print`, `console.log` on one line; `printjson`, `console.dir` indented.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PrintLayout {
    /// On one line.
    Line,
    /// Indented, on several lines.
    Pretty,
}

/// The functions of printing a script has, and the layout of each, in the order they are declared.
pub const PRINTERS: &[(&str, PrintLayout)] = &[
    ("print", PrintLayout::Line),
    ("printjson", PrintLayout::Pretty),
    ("console.log", PrintLayout::Line),
    ("console.info", PrintLayout::Line),
    ("console.warn", PrintLayout::Line),
    ("console.error", PrintLayout::Line),
    ("console.dir", PrintLayout::Pretty),
];

fn printed_text(value: &Printed, layout: PrintLayout) -> String {
    match value {
        Printed::String { text } | Printed::Text { text } => text.clone(),
        Printed::Cursor => text::runtime::CURSOR.to_owned(),
        Printed::Mongo => text::runtime::MONGO.to_owned(),
        Printed::Function { name } => text::runtime::function_named(name),
        Printed::Value { value } => formatted_value(
            value,
            match layout {
                PrintLayout::Line => Layout::OneLine,
                PrintLayout::Pretty => Layout::Pretty { width: PRETTY_WIDTH, level: None },
            },
        ),
    }
}

/// The line one call prints: `print("total", NumberLong(5), { a: 1 })` → `total NumberLong(5) { a: 1 }`.
#[must_use]
pub fn printed_line(values: &[Printed], layout: PrintLayout) -> String {
    values.iter().map(|value| printed_text(value, layout)).collect::<Vec<_>>().join(" ")
}
