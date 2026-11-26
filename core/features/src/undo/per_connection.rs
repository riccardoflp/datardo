//! Ported from `src/features/undo/per-connection.ts`
//! Feature: undo.per-connection — turns the undo history off for one connection, for example one whose bulk writes
//! are too large to keep, and back on.

use super::text::connection_text;
use super::types::{app_step, nothing_to_do};
use datardo_shared::connection::ConnectionView;
use datardo_shared::feature::{
    Answers, Context, Decided, NO_DANGER, OperationFeature, Outcome, Plan, Undo, refuse, run,
};
use datardo_shared::json::Json;
use datardo_shared::state::connections::saved_connection;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The two variants: **Stop keeping undo history** and **Keep undo history**.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeepVariant {
    /// **Stop keeping undo history**.
    Stop,
    /// **Keep undo history**.
    Keep,
}

/// The variant the feature was started with: the variant of its command, or `args.variant`.
#[must_use]
pub fn variant_of(answers: &Answers) -> Option<KeepVariant> {
    let args = answers.get("args")?;
    let value = match args {
        Json::Object(fields) => fields.get("variant")?,
        other => other,
    };
    match value.as_str()? {
        "stop" => Some(KeepVariant::Stop),
        "keep" => Some(KeepVariant::Keep),
        _ => None,
    }
}

/// Whether a variant is offered on a connection: **Stop…** on one that keeps it, **Keep…** on one that doesn't.
#[must_use]
pub fn is_variant_offered(connection: &ConnectionView, variant: KeepVariant) -> bool {
    !connection.saved.read_only && connection.saved.keeps_undo == (variant == KeepVariant::Stop)
}

/// The title of a variant, as the menus and Go to show it.
#[must_use]
pub fn variant_title(variant: KeepVariant) -> &'static str {
    match variant {
        KeepVariant::Stop => connection_text::STOP,
        KeepVariant::Keep => connection_text::KEEP,
    }
}

/// The line of the connection's tooltip when it does not keep its undo history; none when it does.
#[must_use]
pub fn connection_tooltip(connection: &ConnectionView) -> Option<&'static str> {
    if connection.saved.keeps_undo { None } else { Some(connection_text::NOT_KEPT) }
}

/// Feature: undo.per-connection — `save the connection <name>`, with its undo history off or on.
///
/// # Errors
/// Never.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let variant = variant_of(answers).unwrap_or(KeepVariant::Stop);
    let connection = context.target.connection().and_then(|id| saved_connection(&context.state.connections, id));
    let Some(connection) = connection else {
        return Ok(nothing_to_do(variant_title(variant).to_owned(), connection_text::CANNOT_UNDO.to_owned()));
    };
    if connection.saved.read_only {
        return Ok(refuse("undo.per-connection/read-only", connection_text::read_only(&connection.saved.name)));
    }
    let keeps_undo = variant == KeepVariant::Keep;
    if connection.saved.keeps_undo == keeps_undo {
        return Ok(nothing_to_do(variant_title(variant).to_owned(), connection_text::CANNOT_UNDO.to_owned()));
    }
    Ok(run(Plan {
        title: variant_title(variant).to_owned(),
        steps: vec![app_step(
            "connection.set-keeps-undo",
            json!({ "connection": connection.saved.id, "keepsUndo": keeps_undo }),
            connection_text::save_connection(&connection.saved.name),
        )],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: connection_text::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: vec![],
    }))
}

/// Feature: undo.per-connection.
pub const PER_CONNECTION: OperationFeature = OperationFeature { id: "undo.per-connection", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::undo::note::undo_note;
    use crate::undo::testing::{
        NOW, app_state_with, assert_json, assert_match, cache, changed, context_of, default_undo, local, outcome_of,
        plan_of, with_args,
    };
    use datardo_shared::state::undo::initial_undo_state;
    use datardo_shared::target::Target;

    fn per_connection(connection: &ConnectionView, variant: &str) -> Decided<Outcome> {
        let target = Target::Connection { connection: connection.saved.id.clone() };
        let state = app_state_with(initial_undo_state(), std::slice::from_ref(connection));
        plan(&context_of("undo.per-connection", state, NOW, target), &with_args(json!(variant), &json!({})))
    }

    mod undo_per_connection {
        use super::*;

        #[test]
        fn saves_the_connection_with_its_undo_history_off_and_its_writes_are_then_not_recorded() {
            assert_json(
                &plan_of(per_connection(&local(), "stop")).steps,
                &json!([{
                    "kind": "app",
                    "action": "connection.set-keeps-undo",
                    "args": { "connection": "c-local", "keepsUndo": false },
                    "text": "save the connection Local",
                }]),
            );
            let stopped = changed(&local(), &json!({ "keepsUndo": false }));
            let note = undo_note(&stopped, &Undo::Keeps { keeps: Json::Null }, 1.0, &default_undo());
            assert!(!note.recorded);
            assert_eq!(note.line, "The undo history is off for this connection: this can't be undone.");
            assert_eq!(connection_tooltip(&stopped), Some("Changes aren't kept in the undo history"));
        }

        #[test]
        fn records_the_next_writes_again_after_keep_undo_history() {
            let stopped = changed(&local(), &json!({ "keepsUndo": false }));
            assert!(is_variant_offered(&stopped, KeepVariant::Keep));
            assert!(!is_variant_offered(&stopped, KeepVariant::Stop));
            assert_match(
                &plan_of(per_connection(&stopped, "keep")).steps[0],
                &json!({ "args": { "keepsUndo": true } }),
            );
        }

        #[test]
        fn is_refused_on_a_read_only_connection_which_records_nothing_whatever_this_choice() {
            let read_only = changed(&local(), &json!({ "readOnly": true }));
            assert_match(
                &outcome_of(per_connection(&read_only, "stop")),
                &json!({ "kind": "refuse", "code": "undo.per-connection/read-only" }),
            );
            assert!(!is_variant_offered(&read_only, KeepVariant::Stop));
            assert!(!undo_note(&read_only, &Undo::Keeps { keeps: Json::Null }, 1.0, &default_undo()).recorded);
        }

        #[test]
        fn works_the_same_on_a_mongodb_and_on_a_redis_connection() {
            assert_match(
                &plan_of(per_connection(&cache(), "stop")).steps[0],
                &json!({
                    "action": "connection.set-keeps-undo",
                    "args": { "connection": "c-cache", "keepsUndo": false },
                }),
            );
        }
    }
}
