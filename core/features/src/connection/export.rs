//! Ported from `src/features/connection/export.ts`
//! Feature: connection.export — writes the chosen connections to a file for Datardo, for Compass, or as a list of
//! connection strings, with or without their passwords. The questions carry names and choices; the main process reads
//! the secrets and writes the file (`connection.write-file`).

use super::edit::by_folder;
use super::text::{file_text, transfer_text};
use super::types::{OptionSecrets, arguments_of, connections_of, file_of_connection, json_fields, nothing_to_do};
use super::write_file::{ExportFormat, ExportSecrets, export_notes};
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{
    After, Answers, Context, Danger, Decided, FileAction, FileContent, FileStep, Level, NO_DANGER, OperationFeature,
    Outcome, Plan, Step, Undo, ask, need_read, refuse, run,
};
use datardo_shared::json::Json;
use datardo_shared::question::{Choice, Field, PickMany, PickOne, Question, TextField, TextRule};
use serde_json::json;
use std::collections::HashSet;

const FORMATS: [ExportFormat; 3] = [ExportFormat::Datardo, ExportFormat::Compass, ExportFormat::List];
const MODES: [ExportSecrets; 3] = [ExportSecrets::Remove, ExportSecrets::Encrypt, ExportSecrets::Include];

fn format_value(format: ExportFormat) -> &'static str {
    match format {
        ExportFormat::Datardo => "datardo",
        ExportFormat::Compass => "compass",
        ExportFormat::List => "list",
    }
}

fn mode_value(mode: ExportSecrets) -> &'static str {
    match mode {
        ExportSecrets::Remove => "remove",
        ExportSecrets::Encrypt => "encrypt",
        ExportSecrets::Include => "include",
    }
}

/// The file the save dialog proposes for each format, in the home folder.
#[must_use]
pub fn proposed_name(format: ExportFormat) -> &'static str {
    match format {
        ExportFormat::Datardo => "datardo-connections.json",
        ExportFormat::Compass => "compass-connections.json",
        ExportFormat::List => "connections.txt",
    }
}

fn describe(connection: &ConnectionView) -> String {
    let saved = &connection.saved;
    let mut parts = vec![if saved.engine == EngineName::Mongodb { "MongoDB" } else { "Redis" }.to_owned()];
    parts.extend(saved.folder.clone());
    if saved.ssh.is_some() {
        parts.push("SSH".to_owned());
    }
    if saved.tls.is_some() {
        parts.push("TLS".to_owned());
    }
    if saved.publishes_to.is_some() {
        parts.push("redis-oplog".to_owned());
    }
    if saved.read_only {
        parts.push("read-only".to_owned());
    }
    parts.join(" · ")
}

fn one(title: &str, field: Field) -> Outcome {
    ask(Question {
        title: title.to_owned(),
        text: None,
        button: transfer_text::NEXT.to_owned(),
        fields: vec![field],
        element: None,
        about: None,
        key: None,
    })
}

fn choice(value: &str, label: &str, description: Option<String>) -> Choice {
    Choice { value: value.to_owned(), label: label.to_owned(), description, color: None, element: None }
}

fn choose_question(saved: &[ConnectionView], folder: Option<&str>) -> Outcome {
    let sorted = by_folder(saved);
    let checked = sorted
        .iter()
        .filter(|each| folder.is_none() || each.saved.folder.as_deref() == folder)
        .map(|each| each.saved.id.as_str().to_owned())
        .collect();
    one(
        transfer_text::EXPORT_TITLE,
        Field::PickMany(PickMany {
            key: "chosen".to_owned(),
            label: transfer_text::CHOOSE_EXPORT.to_owned(),
            choices: sorted
                .iter()
                .map(|each| choice(each.saved.id.as_str(), &each.saved.name, Some(describe(each))))
                .collect(),
            default: Some(checked),
        }),
    )
}

fn format_question(chosen: &[&ConnectionView]) -> Outcome {
    let has_mongo = chosen.iter().any(|one| one.saved.engine == EngineName::Mongodb);
    let offered = FORMATS.into_iter().filter(|each| *each != ExportFormat::Compass || has_mongo);
    one(
        transfer_text::FORMAT_TITLE,
        Field::PickOne(PickOne {
            key: "format".to_owned(),
            label: transfer_text::FORMAT_TITLE.to_owned(),
            choices: offered.map(|each| choice(format_value(each), transfer_text::format_names(each), None)).collect(),
            default: Some("datardo".to_owned()),
        }),
    )
}

fn passwords_question(format: ExportFormat) -> Outcome {
    let offered = MODES.into_iter().filter(|each| *each != ExportSecrets::Encrypt || format != ExportFormat::List);
    one(
        transfer_text::PASSWORDS_TITLE,
        Field::PickOne(PickOne {
            key: "secrets".to_owned(),
            label: transfer_text::INCLUDE_PASSWORDS.to_owned(),
            choices: offered.map(|each| choice(mode_value(each), transfer_text::modes(each), None)).collect(),
            default: Some("remove".to_owned()),
        }),
    )
}

fn secret_field(key: &str, label: &str, rule: TextRule) -> Field {
    Field::Text(TextField {
        key: key.to_owned(),
        label: label.to_owned(),
        default: None,
        placeholder: None,
        secret: Some(true),
        selection: None,
        rules: Some(vec![rule]),
    })
}

fn passphrase_question(answers: &Answers) -> Option<Outcome> {
    let Some(first) = answers.get("passphrase").and_then(Json::as_str) else {
        return Some(one(
            transfer_text::PASSPHRASE_1,
            secret_field(
                "passphrase",
                transfer_text::PASSPHRASE_1,
                TextRule::Pattern {
                    pattern: "^[\\s\\S]{8,}$".to_owned(),
                    message: transfer_text::AT_LEAST_8.to_owned(),
                },
            ),
        ));
    };
    if answers.get("passphrase2").is_some_and(Json::is_string) {
        return None;
    }
    Some(one(
        transfer_text::PASSPHRASE_2,
        secret_field(
            "passphrase2",
            transfer_text::SAME_AGAIN,
            TextRule::Equals { value: first.to_owned(), message: transfer_text::NO_MATCH.to_owned() },
        ),
    ))
}

/// What goes into the file: the chosen connections whose connection string is saved, and the linked Redis ones.
#[derive(Clone, PartialEq, Debug)]
pub struct Exported<'a> {
    /// The connections written.
    pub connections: Vec<&'a ConnectionView>,
    /// How many were added because a MongoDB one links to them.
    pub linked: usize,
}

/// What goes into the file: the chosen connections whose connection string is saved, and the linked Redis ones.
#[must_use]
pub fn exported<'a>(saved: &'a [ConnectionView], chosen: &[&'a ConnectionView], format: ExportFormat) -> Exported<'a> {
    let written: Vec<&ConnectionView> = chosen.iter().copied().filter(|each| each.secrets.connection_string).collect();
    let ids: HashSet<&str> = written.iter().map(|each| each.saved.id.as_str()).collect();
    let linked: Vec<&ConnectionView> = if format == ExportFormat::Datardo {
        saved
            .iter()
            .filter(|each| {
                !ids.contains(each.saved.id.as_str())
                    && each.secrets.connection_string
                    && written.iter().any(|mongo| mongo.saved.publishes_to.as_ref() == Some(&each.saved.id))
            })
            .collect()
    } else {
        Vec::new()
    };
    let count = linked.len();
    let mut connections = written;
    connections.extend(linked);
    Exported { connections, linked: count }
}

fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

/// What was answered: the connections, the format and the passwords.
struct Answered<'a> {
    chosen: Vec<&'a ConnectionView>,
    format: ExportFormat,
    secrets: ExportSecrets,
}

enum Asked<'a> {
    Outcome(Outcome),
    Answered(Answered<'a>),
}

/// The questions, in order, until each has an answer; then what was answered.
fn answered<'a>(saved: &'a [ConnectionView], answers: &Answers) -> Asked<'a> {
    let Some(picked) = answers.get("chosen").and_then(Json::as_array) else {
        let folder = arguments_of(answers).get("folder").and_then(Json::as_str).filter(|folder| !folder.is_empty());
        return Asked::Outcome(choose_question(saved, folder));
    };
    let chosen: Vec<&ConnectionView> = by_folder(saved)
        .into_iter()
        .filter(|each| picked.iter().any(|value| value.as_str() == Some(each.saved.id.as_str())))
        .collect();
    let given = answers.get("format").and_then(Json::as_str);
    let Some(format) = FORMATS.into_iter().find(|each| Some(format_value(*each)) == given) else {
        return Asked::Outcome(format_question(&chosen));
    };
    let given = answers.get("secrets").and_then(Json::as_str);
    let Some(secrets) = MODES.into_iter().find(|each| Some(mode_value(*each)) == given) else {
        return Asked::Outcome(passwords_question(format));
    };
    if secrets == ExportSecrets::Encrypt
        && let Some(question) = passphrase_question(answers)
    {
        return Asked::Outcome(question);
    }
    Asked::Answered(Answered { chosen, format, secrets })
}

fn clear_text() -> Danger {
    Danger::Confirm {
        text: format!("{}\n{}", transfer_text::CLEAR_TITLE, transfer_text::CLEAR_DETAIL),
        button: transfer_text::CLEAR_BUTTON.to_owned(),
    }
}

/// Feature: connection.export — asks which, the format, the passwords and where; then `write <path>`.
///
/// # Errors
///
/// None: it always decides.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let saved = &connections_of(&context.state).saved;
    if saved.is_empty() {
        return Ok(refuse("connection.export/no-connections", transfer_text::NO_CONNECTIONS));
    }
    let Answered { chosen, format, secrets } = match answered(saved, answers) {
        Asked::Outcome(outcome) => return Ok(outcome),
        Asked::Answered(answered) => answered,
    };
    let Some(place) = answers.get("path") else {
        return Ok(need_read("path", "connection.export:path", json!({ "name": proposed_name(format) })));
    };
    let Some(path) = json_fields(Some(place)).get("path").and_then(Json::as_str) else {
        return Ok(nothing_to_do(transfer_text::EXPORT_TITLE, transfer_text::CANNOT_UNDO_EXPORT));
    };
    let Exported { connections, linked } = exported(saved, &chosen, format);
    let in_file = if format == ExportFormat::Compass {
        connections.iter().filter(|each| each.saved.engine == EngineName::Mongodb).count()
    } else {
        connections.len()
    };
    let mut notes = Vec::new();
    if linked > 0 {
        notes.push(file_text::linked_added(linked));
    }
    let files: Vec<_> = connections
        .iter()
        .map(|each| file_of_connection(&each.saved, each.address.as_deref().unwrap_or(""), &OptionSecrets::default()))
        .collect();
    notes.extend(export_notes(&files, format));
    let passphrase = answers.get("passphrase").and_then(Json::as_str).unwrap_or("");
    let done = transfer_text::exported(in_file, file_name(path));
    let text = if notes.is_empty() { done } else { format!("{done}{}", transfer_text::note(&notes.join("; "))) };
    let ids: Vec<&str> = connections.iter().map(|each| each.saved.id.as_str()).collect();
    let step = FileStep {
        text: transfer_text::write(path),
        on_failure: None,
        group: None,
        action: FileAction::Write,
        path: path.to_owned(),
        content: Some(FileContent {
            writer: "connection.write-file".to_owned(),
            args: json!({
                "ids": ids,
                "format": format_value(format),
                "secrets": mode_value(secrets),
                "passphrase": passphrase,
            }),
        }),
    };
    Ok(run(Plan {
        title: transfer_text::EXPORT_TITLE.to_owned(),
        steps: vec![Step::File(step)],
        danger: if secrets == ExportSecrets::Include { clear_text() } else { NO_DANGER },
        touches: None,
        undo: Undo::Cannot { cannot: transfer_text::CANNOT_UNDO_EXPORT.to_owned() },
        publishes: false,
        after: vec![After::Notify { level: Level::Success, text, actions: None, details: None, element: None }],
    }))
}

/// Feature: connection.export.
pub const FEATURE: OperationFeature = OperationFeature { id: "connection.export", plan };

#[cfg(test)]
mod connection_export {
    use super::*;
    use crate::connection::testing::{
        answers, app_context, assert_match, decided, merged, mongo_connection, notified, plan_of, question_of,
        redis_connection, secrets, state_of,
    };

    fn context() -> Context {
        let linked = mongo_connection(&json!({ "publishesTo": "c-cache" }));
        let lost = mongo_connection(&json!({
            "id": "c-lost",
            "name": "Lost",
            "secrets": secrets(&json!({ "connectionString": false, "password": true })),
        }));
        app_context("connection.export", state_of(&[linked, redis_connection(&json!({})), lost]))
    }

    fn chosen(more: Json) -> Json {
        merged(json!({ "chosen": ["c-local"], "format": "datardo" }), &more)
    }

    fn exporting(context: &Context, given: Json) -> Json {
        decided(plan(context, &answers(given)))
    }

    fn values(field: &Json) -> Vec<Json> {
        field["choices"].as_array().into_iter().flatten().map(|choice| choice["value"].clone()).collect()
    }

    #[test]
    fn offers_without_passwords_first_and_no_encryption_for_a_list() {
        let context = context();
        let field = question_of(&exporting(&context, chosen(json!({}))))["fields"][0].clone();
        assert_eq!(values(&field), [json!("remove"), json!("encrypt"), json!("include")]);
        let list = question_of(&exporting(&context, chosen(json!({ "format": "list" }))))["fields"][0].clone();
        assert_eq!(values(&list), [json!("remove"), json!("include")]);
    }

    #[test]
    fn started_on_a_folder_checks_only_its_connections() {
        let context = app_context(
            "connection.export",
            state_of(&[mongo_connection(&json!({})), redis_connection(&json!({ "folder": "Work" }))]),
        );
        let field = question_of(&exporting(&context, json!({ "args": { "folder": "Work" } })))["fields"][0].clone();
        assert_match(&field, &json!({ "default": ["c-cache"] }));
    }

    #[test]
    fn writes_the_file_in_the_main_process_the_step_carries_ids_and_choices_no_secret() {
        let plan =
            plan_of(&exporting(&context(), chosen(json!({ "secrets": "remove", "path": { "path": "D:/c.json" } }))));
        assert_match(
            &plan["steps"],
            &json!([{
                "kind": "file",
                "action": "write",
                "path": "D:/c.json",
                "content": {
                    "writer": "connection.write-file",
                    "args": { "ids": ["c-local", "c-cache"], "format": "datardo", "secrets": "remove", "passphrase": "" },
                },
            }]),
        );
        assert_eq!(plan["steps"][0]["content"]["args"].as_object().map(serde_json::Map::len), Some(4));
        assert!(notified(&plan).contains("1 linked Redis connection was added"), "{}", notified(&plan));
    }

    #[test]
    fn leaves_out_the_connections_whose_connection_string_is_lost() {
        let plan = plan_of(&exporting(
            &context(),
            json!({ "chosen": ["c-lost", "c-cache"], "format": "list", "secrets": "remove", "path": { "path": "c.txt" } }),
        ));
        assert!(notified(&plan).contains("1 connection exported to c.txt"), "{}", notified(&plan));
    }

    #[test]
    fn confirms_passwords_in_clear_text_and_writes_nothing_when_the_dialog_is_dismissed() {
        let context = context();
        let clear =
            plan_of(&exporting(&context, chosen(json!({ "secrets": "include", "path": { "path": "c.json" } }))));
        assert_match(&clear["danger"], &json!({ "kind": "confirm", "button": "Export with passwords" }));
        let dismissed = plan_of(&exporting(&context, chosen(json!({ "secrets": "remove", "path": null }))));
        assert_eq!(dismissed["steps"], json!([]));
    }

    #[test]
    fn asks_the_passphrase_twice_at_least_8_characters_the_same_again() {
        let context = context();
        let first = question_of(&exporting(&context, chosen(json!({ "secrets": "encrypt" }))))["fields"][0].clone();
        assert_match(&first, &json!({ "key": "passphrase", "secret": true }));
        let second = question_of(&exporting(
            &context,
            chosen(json!({ "secrets": "encrypt", "passphrase": "long enough" })),
        ))["fields"][0]
            .clone();
        assert_match(
            &second,
            &json!({ "key": "passphrase2", "rules": [{ "kind": "equals", "value": "long enough" }] }),
        );
    }

    #[test]
    fn refuses_when_no_connection_is_saved() {
        assert_match(
            &exporting(&app_context("connection.export", state_of(&[])), json!({})),
            &json!({ "kind": "refuse", "code": "connection.export/no-connections" }),
        );
    }

    #[test]
    fn writes_no_part_of_a_password_whatever_it_holds_without_passwords_or_with_a_passphrase() {
        use crate::connection::encryption::fake::FakeCrypto;
        use crate::connection::testing::from_json;
        use crate::connection::types::FileConnection;
        use crate::connection::write_file::{ExportFormat, ExportOptions, ExportSecrets, connections_to_text};
        let cache: FileConnection = from_json(json!({
            "id": "c-cache", "name": "Cache", "engine": "redis", "connectionString": "redis://:p@ss@cache:6379",
            "notes": [],
        }));
        let shop: FileConnection = from_json(json!({
            "id": "c-shop", "name": "Shop", "engine": "mongodb", "connectionString": "mongodb://ada:pa/ss@db1:27017/app",
            "notes": [],
        }));
        for (format, secrets) in [
            (ExportFormat::Datardo, ExportSecrets::Remove),
            (ExportFormat::Datardo, ExportSecrets::Encrypt),
            (ExportFormat::Compass, ExportSecrets::Remove),
            (ExportFormat::Compass, ExportSecrets::Encrypt),
            (ExportFormat::List, ExportSecrets::Remove),
        ] {
            let options = ExportOptions { format, secrets, passphrase: Some("a passphrase".to_owned()) };
            let text = connections_to_text(&[cache.clone(), shop.clone()], &options, &FakeCrypto::new())
                .map(|written| written.text)
                .unwrap_or_default();
            assert!(text.contains("mongodb://ada@db1:27017/app"), "{text}");
            if format != ExportFormat::Compass {
                assert!(text.contains("redis://cache:6379"), "{text}");
            }
            for part in ["p@ss", "ss@", "pa/ss"] {
                assert!(!text.contains(part), "{part} in {text}");
            }
        }
    }

    /// What is excluded from searches in the files of connections (`exclusion-files.test.ts`).
    mod exclusion_files {
        use crate::connection::testing::files::{imported, read, saved_of, written};
        use crate::connection::testing::{assert_match, from_json, merged, state_of};
        use crate::connection::types::FileConnection;
        use crate::connection::write_file::ExportFormat;
        use serde_json::{Value, json};

        fn shop() -> FileConnection {
            from_json(merged(
                json!({
                    "id": "c-shop",
                    "name": "Shop",
                    "engine": "mongodb",
                    "connectionString": "mongodb://db1/shop",
                    "color": "#1e90ff",
                    "databaseColors": { "shop": "teal" },
                    "collectionColors": { "shop.orders": "none" },
                    "notes": [],
                }),
                &json!({ "excluded": true, "exclusions": ["shop.logs"] }),
            ))
        }

        fn has(notes: &[String], note: &str) -> bool {
            notes.iter().any(|each| each == note)
        }

        #[test]
        fn carries_what_is_excluded_from_searches_in_datardo_s_format_importing_the_file_gives_it_back() {
            let text = written(&[shop()], ExportFormat::Datardo).text;
            let file = read(&Value::String(text), None);
            let saved = saved_of(&imported(&file, json!({ "chosen": ["0"], "folder": "no-folder" }), state_of(&[])));
            assert_match(&saved[0], &json!({ "excluded": true, "exclusions": ["shop.logs"] }));
        }

        #[test]
        fn notes_in_compass_s_format_and_in_a_list_that_the_exclusions_were_left_out() {
            assert!(has(
                &written(&[shop()], ExportFormat::Compass).notes,
                "exclusions from searches were left out (Compass doesn't have them)"
            ));
            assert!(has(&written(&[shop()], ExportFormat::List).notes, "exclusions from searches were left out"));
        }
    }
}
