//! Ported from `src/features/document/copy-path.ts`
//! Feature: document.copy-path. Copies the dotted path of a field of the inspected document, to paste it into a filter,
//! a sort or a projection: the names joined by dots, an element of an array by its position (`items.2.qty`), a name
//! with a dot or a `$` as it is.
//!
//! Started with `{ path }`, the names and positions from the top of the document: `["items", 2, "qty"]`.

use super::text;
use super::types::required_arg;
use datardo_shared::feature::{
    After, Answers, Context, Decided, Level, NO_DANGER, OperationFeature, Outcome, Plan, Undo, run,
};
use datardo_shared::json::Json;
use datardo_shared::js::js_number_text;

/// A part of a field path: a name, or a position in an array.
#[derive(Clone, PartialEq, Debug)]
pub enum PathPart {
    /// A name.
    Name(String),
    /// A position.
    Position(f64),
}

/// The field path of names and array positions: `items.2.qty`.
#[must_use]
pub fn field_path(parts: &[PathPart]) -> String {
    parts
        .iter()
        .map(|part| match part {
            PathPart::Name(name) => name.clone(),
            PathPart::Position(position) => js_number_text(*position),
        })
        .collect::<Vec<_>>()
        .join(".")
}

fn part_of(part: &Json) -> Option<PathPart> {
    match part {
        Json::String(name) => Some(PathPart::Name(name.clone())),
        Json::Number(position) => position.as_f64().map(PathPart::Position),
        _ => None,
    }
}

/// Copies the field path to the clipboard; the status line says so.
///
/// # Errors
/// When the feature is started without `path`.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let path = required_arg(context, answers, "path")?;
    let parts: Vec<PathPart> = match &path {
        Json::Array(parts) => parts.iter().filter_map(part_of).collect(),
        Json::String(name) => vec![PathPart::Name(name.clone())],
        _ => Vec::new(),
    };
    Ok(run(Plan {
        title: text::copy::PATH.to_owned(),
        steps: Vec::new(),
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::undo::NOTHING_WRITTEN.to_owned() },
        publishes: false,
        after: vec![
            After::Copy { text: field_path(&parts) },
            After::Notify {
                level: Level::Info,
                text: text::COPIED.to_owned(),
                actions: None,
                details: None,
                element: None,
            },
        ],
    }))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "document.copy-path", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use datardo_shared::feature::{Platform, StartedBy, first_answers};
    use datardo_shared::ids::FeatureId;
    use datardo_shared::state::initial_state;
    use datardo_shared::target::Target;
    use serde_json::json;
    use std::sync::Arc;

    fn copied(path: Json) -> Json {
        let context = Context {
            feature: FeatureId::from("document.copy-path"),
            now: 0.0,
            platform: Platform::Windows,
            started_by: StartedBy::User,
            place: None,
            target: Target::App,
            state: Arc::new(initial_state()),
            zone: datardo_shared::zone::LocalZone::UTC,
        };
        match plan(&context, &first_answers(json!({ "path": path }))) {
            Ok(Outcome::Run { plan }) => serde_json::to_value(&plan.after).unwrap_or_default(),
            other => json!(format!("{other:?}")),
        }
    }

    mod document_copy_path {
        use super::*;

        #[test]
        fn copies_address_city_for_city_inside_address() {
            assert_eq!(copied(json!(["address", "city"]))[0], json!({ "kind": "copy", "text": "address.city" }));
        }

        #[test]
        fn copies_items_2_qty_for_qty_of_the_third_element_of_items() {
            assert_eq!(copied(json!(["items", 2, "qty"]))[0], json!({ "kind": "copy", "text": "items.2.qty" }));
        }

        #[test]
        fn joins_names_with_a_dot_or_a_dollar_as_they_are() {
            assert_eq!(
                copied(json!(["a.b", "$c"])),
                json!([
                    { "kind": "copy", "text": "a.b.$c" },
                    { "kind": "notify", "level": "info", "text": "Copied to the clipboard" },
                ])
            );
        }
    }
}
