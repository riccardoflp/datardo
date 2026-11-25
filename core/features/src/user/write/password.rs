//! Ported from `src/features/user/write/password.ts`
//! The password of a user being created or changed (T21, D41). It is typed or generated in the dialog, sent once in
//! the step, and written `***` in the step's text, the confirmation and the Log (`runner.step-text` masks `pwd` of
//! `createUser` and `updateUser`). After the write, the notification's **Copy password** holds it until the
//! notification closes: the button starts the same feature with `args.copyPassword`, whose plan copies it and sends
//! nothing. No notification text and no refusal repeats it.

use crate::user::text;
use crate::user::types::{UserPlace, start_args, text_of};
use datardo_shared::feature::{After, Answers, NO_DANGER, NotificationAction, Plan, Undo};
use datardo_shared::ids::FeatureId;
use datardo_shared::question::{Field, TextField, TextRule};
use datardo_shared::target::Target;
use serde_json::json;

/// The field **Password**, hidden as it is typed; the dialog adds **Generate**, **Show** or **Hide**, and **Copy**.
#[must_use]
pub fn password_question_field() -> Field {
    Field::Text(TextField {
        key: "password".to_owned(),
        label: text::password::LABEL.to_owned(),
        default: None,
        placeholder: Some(text::password::PLACEHOLDER.to_owned()),
        secret: Some(true),
        selection: None,
        rules: Some(vec![TextRule::NotEmpty { message: text::password::EMPTY.to_owned() }]),
    })
}

/// The password typed or generated: as it is, spaces included; `None` before the dialog was answered.
#[must_use]
pub fn password_answer(answers: &Answers) -> Option<&str> {
    answers.get("password").and_then(|value| value.as_str())
}

/// The target of a button of the notification: the database of the user.
#[must_use]
pub fn place_target(place: &UserPlace) -> Target {
    Target::Database { connection: place.connection.clone(), database: place.database.clone() }
}

/// **Copy password**, which starts `feature` again to copy the password it holds.
#[must_use]
pub fn copy_password_action(feature: &str, place: &UserPlace, password: &str) -> NotificationAction {
    NotificationAction {
        label: text::password::COPY_PASSWORD.to_owned(),
        element: None,
        feature: FeatureId::from(feature),
        target: place_target(place),
        args: Some(json!({ "connection": place.connection, "database": place.database, "copyPassword": password })),
    }
}

/// The password **Copy password** holds, when the feature was started by it.
#[must_use]
pub fn password_to_copy(answers: &Answers) -> Option<String> {
    text_of(&start_args(answers), "copyPassword").map(str::to_owned)
}

/// The plan of **Copy password**: nothing is sent; the password goes to the clipboard.
#[must_use]
pub fn copy_password_plan(password: &str) -> Plan {
    Plan {
        title: text::password::COPY_PLAN.to_owned(),
        steps: vec![],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::password::COPY_PASSWORD_TOOLTIP.to_owned() },
        publishes: false,
        after: vec![After::Copy { text: password.to_owned() }],
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use datardo_shared::feature::first_answers;
    use datardo_shared::ids::ConnectionId;
    use datardo_shared::json::to_json;

    fn place() -> UserPlace {
        UserPlace {
            connection: ConnectionId::from("c-local"),
            connection_name: "Local".to_owned(),
            read_only: false,
            database: "shop".to_owned(),
        }
    }

    #[test]
    fn asks_the_password_hidden_and_not_empty() {
        assert_eq!(
            to_json(&password_question_field()),
            json!({
                "kind": "text",
                "key": "password",
                "label": "Password",
                "placeholder": "password",
                "secret": true,
                "rules": [{ "kind": "not-empty", "message": "Enter a password, or generate one." }],
            })
        );
        let mut answers = first_answers(json!(null));
        answers.insert("password".to_owned(), json!(" s3cret "));
        assert_eq!(password_answer(&answers), Some(" s3cret "));
    }

    #[test]
    fn copies_the_password_the_button_holds_and_sends_nothing() {
        let action = copy_password_action("user.create", &place(), "s3cret");
        assert_eq!(
            to_json(&action),
            json!({
                "label": "Copy password",
                "feature": "user.create",
                "target": { "kind": "database", "connection": "c-local", "database": "shop" },
                "args": { "connection": "c-local", "database": "shop", "copyPassword": "s3cret" },
            })
        );
        let answers = first_answers(action.args.unwrap());
        assert_eq!(password_to_copy(&answers).as_deref(), Some("s3cret"));
        assert_eq!(
            to_json(&copy_password_plan("s3cret")),
            json!({
                "title": "Copy password",
                "steps": [],
                "danger": { "kind": "none" },
                "undo": { "cannot": "Copy the new password: it can't be read back from MongoDB" },
                "publishes": false,
                "after": [{ "kind": "copy", "text": "s3cret" }],
            })
        );
    }
}
