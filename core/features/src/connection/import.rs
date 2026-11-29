//! Ported from `src/features/connection/import.ts`
//! Feature: connection.import — adds connections from a MongoDB Compass export, a Datardo or Mongoster export, or a
//! list of connection strings of either engine, from a file or the clipboard. The main process reads the file or the
//! clipboard and decrypts (`connection.import:source`, `connection.import:parse`); the window gets names and choices.

use super::disconnect::{disconnect_step, has_client};
use super::importing::notes::security_notes;
use super::move_to_folder::new_folder_question;
use super::parts::exclusion_text::organize_counts_of;
use super::read_file::is_encrypted;
use super::redis_string::redis_from_string;
use super::save::new_connection_id;
use super::text::{file_text, organize_text, plan_text, transfer_text};
use super::types::{
    FileConnection, FileConnections, FileFormat, Given, app_step, arguments_of, connection_of_file, connections_of,
    folders_in_use, hosts_of, json_fields, numbered_name,
};
use super::write_file::organized;
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{
    After, Answers, Context, Decided, Level, NO_DANGER, OperationFeature, Outcome, Plan, Step, Undo, ask, need_read,
    refuse, run,
};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::js_trim;
use datardo_shared::json::{Json, to_json};
use datardo_shared::question::{Choice, Field, PickMany, PickOne, Question, TextField};
use datardo_shared::state::connections::connection_state;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{HashMap, HashSet};

/// What `connection.import:source` answers: the text and where it came from, or nothing when the dialog was closed.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct ImportSource {
    /// The text read.
    pub text: String,
    /// The name of the file, or **the clipboard**.
    pub name: String,
}

/// Where the imported connections go.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum ImportFolder {
    /// Their own folders, from the file.
    FromFile,
    /// No folder.
    None,
    /// One folder.
    One {
        /// The folder.
        folder: String,
    },
}

/// What to do with the names already taken.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Taken {
    /// Leave them out.
    Skip,
    /// Replace the saved connections.
    Replace,
    /// Add them with a number after the name.
    Keep,
}

/// What was chosen: the connections, what to do with the names taken, and where they go.
#[derive(Clone, PartialEq, Debug)]
pub struct ImportChoices {
    /// The connections chosen.
    pub chosen: Vec<FileConnection>,
    /// Every connection of the file, which a redis-oplog link of a Datardo file names by its id.
    pub all: Option<Vec<FileConnection>>,
    /// The indexes of the connections whose name and connection string are those of a saved one.
    pub same: Vec<usize>,
    /// The saved connections.
    pub saved: Vec<ConnectionView>,
    /// What to do with the names taken.
    pub taken: Taken,
    /// Where they go.
    pub folder: ImportFolder,
}

/// What `connection.import:parse` answers: the connections, and which have the saved connection string of their name.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportParsed {
    /// The connections read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<FileConnections>,
    /// Whether the passphrase was wrong.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrong_passphrase: Option<bool>,
    /// The indexes of the connections whose name and connection string are those of a saved one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub same: Option<Vec<usize>>,
}

/// A value found, or the outcome that asks or reads what is missing.
enum Next<T> {
    Value(T),
    Outcome(Box<Outcome>),
}

fn source_of(answers: &Answers) -> Option<Option<ImportSource>> {
    let read = answers.get("source-read")?;
    let fields = json_fields(Some(read));
    Some(match (fields.get("text").and_then(Json::as_str), fields.get("name").and_then(Json::as_str)) {
        (Some(text), Some(name)) => Some(ImportSource { text: text.to_owned(), name: name.to_owned() }),
        _ => None,
    })
}

fn choice(value: &str, label: &str) -> Choice {
    Choice { value: value.to_owned(), label: label.to_owned(), description: None, color: None, element: None }
}

fn question(title: &str, text: Option<String>, fields: Vec<Field>) -> Outcome {
    ask(Question {
        title: title.to_owned(),
        text,
        button: transfer_text::IMPORT_BUTTON.to_owned(),
        fields,
        element: None,
        about: None,
        key: None,
    })
}

fn where_question() -> Outcome {
    question(
        transfer_text::IMPORT_TITLE,
        None,
        vec![Field::PickOne(PickOne {
            key: "source".to_owned(),
            label: transfer_text::WHERE.to_owned(),
            choices: vec![choice("file", transfer_text::FROM_FILE), choice("clipboard", transfer_text::FROM_CLIPBOARD)],
            default: Some("file".to_owned()),
        })],
    )
}

fn passphrase_question(attempt: usize) -> Outcome {
    let text = if attempt == 1 { transfer_text::PASSPHRASE } else { transfer_text::WRONG_PASSPHRASE };
    question(
        transfer_text::PASSPHRASE_TITLE,
        Some(text.to_owned()),
        vec![Field::Text(TextField {
            key: format!("passphrase-{attempt}"),
            label: transfer_text::PASSPHRASE_TITLE.to_owned(),
            default: None,
            placeholder: None,
            secret: Some(true),
            selection: None,
            rules: None,
        })],
    )
}

fn parsed_of(read: &Json) -> Decided<ImportParsed> {
    Ok(serde_json::from_value(read.clone())?)
}

/// The connections of the file, read with the passphrases given until one is right; or what to ask or read next.
fn parsed(source: &ImportSource, answers: &Answers) -> Decided<Next<ImportParsed>> {
    if !is_encrypted(&source.text) {
        return Ok(match answers.get("parsed-0") {
            None => Next::Outcome(Box::new(need_read(
                "parsed-0",
                "connection.import:parse",
                json!({ "text": source.text }),
            ))),
            Some(read) => Next::Value(parsed_of(read)?),
        });
    }
    let mut attempt = 1;
    loop {
        let Some(passphrase) = answers.get(&format!("passphrase-{attempt}")).and_then(Json::as_str) else {
            return Ok(Next::Outcome(Box::new(passphrase_question(attempt))));
        };
        let key = format!("parsed-{attempt}");
        let Some(read) = answers.get(&key) else {
            return Ok(Next::Outcome(Box::new(need_read(
                &key,
                "connection.import:parse",
                json!({ "text": source.text, "passphrase": passphrase }),
            ))));
        };
        let read = parsed_of(read)?;
        if read.wrong_passphrase != Some(true) {
            return Ok(Next::Value(read));
        }
        attempt += 1;
    }
}

fn skipped_text(file: &FileConnections) -> String {
    if file.skipped == 0 {
        String::new()
    } else {
        transfer_text::not_connections(file.skipped, file.format == FileFormat::List)
    }
}

fn choose_question(source: &ImportSource, file: &FileConnections, choices: &ImportChoices) -> Outcome {
    let placeholder =
        transfer_text::found(transfer_text::formats(file.format), file.connections.len(), &skipped_text(file));
    let default = (0..file.connections.len())
        .filter(|index| !choices.same.contains(index))
        .map(|index| index.to_string())
        .collect();
    let items = file
        .connections
        .iter()
        .enumerate()
        .map(|(index, each)| Choice {
            description: Some(describe(each, &choices.saved, &file.connections, choices.same.contains(&index))),
            ..choice(&index.to_string(), &each.name)
        })
        .collect();
    question(
        &transfer_text::choose_title(&source.name),
        None,
        vec![Field::PickMany(PickMany {
            key: "chosen".to_owned(),
            label: placeholder,
            choices: items,
            default: Some(default),
        })],
    )
}

/// What an item of the list says of a connection: engine, host, whether it exists, its settings, what it does beyond
/// its host and its notes. `all` is every connection of the file, which a redis-oplog link names.
#[must_use]
pub fn describe(connection: &FileConnection, saved: &[ConnectionView], all: &[FileConnection], same: bool) -> String {
    let exists = saved.iter().any(|each| each.saved.name == connection.name);
    let mut parts = vec![if connection.engine == EngineName::Mongodb { "MongoDB" } else { "Redis" }.to_owned()];
    parts.extend(Some(hosts_of(connection.engine, &connection.connection_string)).filter(|hosts| !hosts.is_empty()));
    if exists {
        parts.push(if same { transfer_text::SAME } else { transfer_text::EXISTS }.to_owned());
    }
    parts.extend(connection.folder.clone());
    parts.extend(connection.color.as_ref().map(|color| color.as_str().to_owned()));
    parts.extend(organize_counts_of(&organized(connection)));
    if connection.read_only == Some(true) {
        parts.push("read-only".to_owned());
    }
    parts.extend(security_notes(connection, all));
    parts.extend(connection.notes.iter().cloned());
    parts.join(" · ")
}

fn taken_question(names: &[String]) -> Outcome {
    let first = names.first().map_or("", String::as_str);
    let said = if names.len() == 1 {
        transfer_text::one_taken(first)
    } else {
        format!(
            "{} {}",
            transfer_text::many_taken(names.len()),
            names.iter().take(10).cloned().collect::<Vec<_>>().join(", ")
        )
    };
    question(
        transfer_text::IMPORT_TITLE,
        Some(format!("{said}\n{}", transfer_text::TAKEN_DETAIL)),
        vec![Field::PickOne(PickOne {
            key: "taken".to_owned(),
            label: transfer_text::IMPORT_TITLE.to_owned(),
            choices: vec![
                choice("skip", transfer_text::SKIP),
                choice("replace", transfer_text::REPLACE),
                choice("keep", transfer_text::KEEP_BOTH),
            ],
            default: Some("skip".to_owned()),
        })],
    )
}

fn folder_question(context: &Context, from_file: bool) -> Outcome {
    let mut choices = Vec::new();
    if from_file {
        choices.push(choice("from-file", transfer_text::FOLDERS_FROM_FILE));
    }
    choices.push(choice("no-folder", organize_text::NO_FOLDER));
    choices.extend(folders_in_use(&context.state).iter().map(|folder| choice(&format!("folder:{folder}"), folder)));
    choices.push(choice("new-folder", organize_text::NEW_FOLDER));
    question(
        transfer_text::FOLDER_TITLE,
        None,
        vec![Field::PickOne(PickOne {
            key: "folder".to_owned(),
            label: transfer_text::FOLDER_PLACEHOLDER.to_owned(),
            choices,
            default: None,
        })],
    )
}

/// Where the imported connections go: their own folders, one folder, none; or the question to ask.
fn folder_choice(context: &Context, answers: &Answers, chosen: &[FileConnection]) -> Next<ImportFolder> {
    if let Some(started) =
        arguments_of(answers).get("folder").and_then(Json::as_str).filter(|started| !started.is_empty())
    {
        return Next::Value(ImportFolder::One { folder: started.to_owned() });
    }
    let Some(picked) = answers.get("folder") else {
        return Next::Outcome(Box::new(folder_question(context, chosen.iter().any(|each| each.folder.is_some()))));
    };
    match picked.as_str() {
        Some("from-file") => Next::Value(ImportFolder::FromFile),
        Some("new-folder") => match answers.get("folderName").and_then(Json::as_str) {
            Some(typed) => Next::Value(ImportFolder::One { folder: js_trim(typed).to_owned() }),
            None => Next::Outcome(Box::new(ask(new_folder_question("folderName")))),
        },
        Some(picked) => match picked.strip_prefix("folder:") {
            Some(folder) => Next::Value(ImportFolder::One { folder: folder.to_owned() }),
            None => Next::Value(ImportFolder::None),
        },
        None => Next::Value(ImportFolder::None),
    }
}

/// Feature: connection.import — asks where, the passphrase, which, what to do with taken names and the folder.
///
/// # Errors
///
/// What `connection.import:parse` answered is not what it answers.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let answered = answers.get("source").filter(|value| !value.is_null());
    let where_ = answered.or_else(|| arguments_of(answers).get("source")).and_then(Json::as_str);
    let Some(where_) = where_.filter(|where_| *where_ == "file" || *where_ == "clipboard") else {
        return Ok(where_question());
    };
    let Some(source) = source_of(answers) else {
        return Ok(need_read("source-read", "connection.import:source", json!({ "source": where_ })));
    };
    let Some(source) = source else {
        return Ok(import_plan(
            context,
            &ImportChoices {
                chosen: Vec::new(),
                all: None,
                same: Vec::new(),
                saved: Vec::new(),
                taken: Taken::Skip,
                folder: ImportFolder::None,
            },
        ));
    };
    let read = match parsed(&source, answers)? {
        Next::Outcome(outcome) => return Ok(*outcome),
        Next::Value(read) => read,
    };
    let file = read.file.unwrap_or(FileConnections { format: FileFormat::List, connections: Vec::new(), skipped: 0 });
    if file.connections.is_empty() {
        return Ok(refuse(
            "connection.import/nothing-found",
            transfer_text::nothing_found(&source.name, &skipped_text(&file)),
        ));
    }
    let saved = connections_of(&context.state).saved.clone();
    let base = ImportChoices {
        chosen: Vec::new(),
        all: None,
        same: read.same.unwrap_or_default(),
        saved,
        taken: Taken::Skip,
        folder: ImportFolder::None,
    };
    let Some(picked) = answers.get("chosen").and_then(Json::as_array) else {
        return Ok(choose_question(&source, &file, &base));
    };
    let chosen: Vec<FileConnection> = file
        .connections
        .iter()
        .enumerate()
        .filter(|(index, _)| picked.iter().any(|value| value.as_str() == Some(index.to_string().as_str())))
        .map(|(_, each)| each.clone())
        .collect();
    let mut taken: Vec<String> = Vec::new();
    for each in &chosen {
        if base.saved.iter().any(|other| other.saved.name == each.name) && !taken.contains(&each.name) {
            taken.push(each.name.clone());
        }
    }
    let answer = answers.get("taken");
    if !taken.is_empty() && answer.is_none() {
        return Ok(taken_question(&taken));
    }
    let folder = match folder_choice(context, answers, &chosen) {
        Next::Outcome(outcome) => return Ok(*outcome),
        Next::Value(folder) => folder,
    };
    let taken = match answer.and_then(Json::as_str) {
        Some("replace") => Taken::Replace,
        Some("keep") => Taken::Keep,
        _ => Taken::Skip,
    };
    Ok(import_plan(context, &ImportChoices { chosen, all: Some(file.connections), taken, folder, ..base }))
}

/// The id and the name a connection was saved under.
#[derive(Clone, PartialEq, Eq, Debug)]
struct SavedAs {
    id: ConnectionId,
    name: String,
}

/// The plan being built: its steps, the names and ids taken so far, and what the notification counts.
struct Building<'a> {
    context: &'a Context,
    choices: &'a ImportChoices,
    steps: Vec<Step>,
    names: HashSet<String>,
    ids: Vec<String>,
    /// The id and the name each connection of the file was saved under (by its content: the TypeScript core keys
    /// them by the object).
    saved: Vec<(FileConnection, SavedAs)>,
    /// The Redis connections saved or added, by host, port and user name.
    redis: HashMap<String, SavedAs>,
    added: usize,
    replaced: usize,
    skipped: usize,
    without: Vec<String>,
}

impl Building<'_> {
    fn saved_as(&self, file: &FileConnection) -> Option<&SavedAs> {
        self.saved.iter().find(|(each, _)| each == file).map(|(_, saved)| saved)
    }
}

fn address_key(connection_string: &str) -> Option<String> {
    redis_from_string(connection_string)
        .ok()
        .map(|fields| format!("{}:{}:{}", fields.host, fields.port, fields.username))
}

fn folder_for(building: &Building<'_>, connection: &FileConnection) -> Option<String> {
    match &building.choices.folder {
        ImportFolder::FromFile => connection.folder.clone(),
        ImportFolder::None => None,
        ImportFolder::One { folder } => (!folder.is_empty()).then(|| folder.clone()),
    }
}

fn save_step(
    building: &mut Building<'_>,
    file: &FileConnection,
    given: &Given,
    before: Option<&ConnectionView>,
) -> SavedAs {
    let save = connection_of_file(file, given, before.map(|before| &before.saved));
    let text = match before {
        None => plan_text::save_connection(&given.name),
        Some(_) => transfer_text::replace_step(&given.name),
    };
    building.steps.push(Step::App(app_step("connection.import-one", to_json(&save), text)));
    let saved = SavedAs { id: given.id.clone(), name: given.name.clone() };
    building.saved.push((file.clone(), saved.clone()));
    building.names.insert(given.name.clone());
    if file.engine == EngineName::Redis
        && let Some(key) = address_key(&file.connection_string)
    {
        building.redis.entry(key).or_insert_with(|| saved.clone());
    }
    saved
}

fn new_id(building: &mut Building<'_>) -> ConnectionId {
    let taken: Vec<&str> = building.ids.iter().map(String::as_str).collect();
    let id = new_connection_id(building.context.now, &taken);
    building.ids.push(id.as_str().to_owned());
    id
}

fn import_one(building: &mut Building<'_>, file: &FileConnection) {
    let choices = building.choices;
    let before = choices.saved.iter().find(|each| each.saved.name == file.name);
    let folder = folder_for(building, file);
    if before.is_some() && choices.taken == Taken::Skip {
        building.skipped += 1;
        return;
    }
    if file.notes.iter().any(|note| note == file_text::NO_PASSWORD || note == file_text::ENCRYPTED) {
        building.without.push(file.name.clone());
    }
    if let Some(before) = before.filter(|before| choices.taken == Taken::Replace && before.saved.engine == file.engine)
    {
        if has_client(connection_state(connections_of(&building.context.state), &before.saved.id)) {
            building.steps.push(Step::App(disconnect_step(before)));
        }
        let given = Given { id: before.saved.id.clone(), name: before.saved.name.clone(), folder };
        save_step(building, file, &given, Some(before));
        building.replaced += 1;
        return;
    }
    let name = if before.is_none() { file.name.clone() } else { numbered_name(&file.name, &building.names) };
    let id = new_id(building);
    save_step(building, file, &Given { id, name, folder }, None);
    building.added += 1;
}

/// The Redis connection a link leads to: one imported now, one saved with the same address, or a new one.
fn link_target(building: &mut Building<'_>, mongo: &FileConnection) -> Option<SavedAs> {
    let oplog = mongo.oplog.as_ref();
    let entry = oplog.and_then(|oplog| oplog.connection.as_ref()).and_then(|connection| {
        building.choices.all.as_ref().and_then(|all| all.iter().find(|each| each.id.as_ref() == Some(connection)))
    });
    if let Some(imported) = entry.and_then(|entry| building.saved_as(entry)) {
        return Some(imported.clone());
    }
    let address =
        oplog.and_then(|oplog| oplog.url.clone()).or_else(|| entry.map(|entry| entry.connection_string.clone()))?;
    let key = address_key(&address)?;
    if let Some(known) = building.redis.get(&key) {
        return Some(known.clone());
    }
    let name = hosts_of(EngineName::Redis, &address);
    let redis = FileConnection::new(&name, EngineName::Redis, &address);
    let folder = folder_for(building, mongo);
    let id = new_id(building);
    let saved = save_step(building, &redis, &Given { id, name, folder }, None);
    building.added += 1;
    Some(saved)
}

fn link(building: &mut Building<'_>, mongo: &FileConnection) {
    let Some(from) = building.saved_as(mongo).cloned() else {
        return;
    };
    if mongo.oplog.is_none() {
        return;
    }
    if let Some(to) = link_target(building, mongo) {
        let text = organize_text::link(&from.name, &to.name);
        building.steps.push(Step::App(app_step(
            "connection.link",
            json!({ "connection": from.id, "to": to.id }),
            text,
        )));
    }
}

fn summary(building: &Building<'_>) -> String {
    let counts = if building.added + building.replaced == 0 {
        transfer_text::NOTHING_IMPORTED.to_owned()
    } else {
        transfer_text::imported(building.added, building.replaced, building.skipped)
    };
    let names = building.without.iter().take(5).cloned().collect::<Vec<_>>().join(", ");
    if names.is_empty() { counts } else { format!("{counts}{}", transfer_text::without_password(&names)) }
}

fn known_redis(saved: &[ConnectionView]) -> HashMap<String, SavedAs> {
    let mut known = HashMap::new();
    for each in saved {
        if each.saved.engine != EngineName::Redis {
            continue;
        }
        if let Some(key) = each.address.as_deref().and_then(address_key) {
            // A later entry of the same key wins, as a `Map` built from pairs keeps the last.
            known.insert(key, SavedAs { id: each.saved.id.clone(), name: each.saved.name.clone() });
        }
    }
    known
}

/// The plan of the import: the Redis connections first, so that the links of the MongoDB ones find them.
#[must_use]
pub fn import_plan(context: &Context, choices: &ImportChoices) -> Outcome {
    let saved = &choices.saved;
    let mut building = Building {
        context,
        choices,
        steps: Vec::new(),
        names: saved.iter().map(|each| each.saved.name.clone()).collect(),
        ids: saved.iter().map(|each| each.saved.id.as_str().to_owned()).collect(),
        saved: Vec::new(),
        redis: known_redis(saved),
        added: 0,
        replaced: 0,
        skipped: 0,
        without: Vec::new(),
    };
    let mut ordered: Vec<&FileConnection> = choices.chosen.iter().collect();
    ordered.sort_by_key(|each| each.engine != EngineName::Redis);
    for each in &ordered {
        import_one(&mut building, each);
    }
    for each in &ordered {
        link(&mut building, each);
    }
    let after = vec![After::Notify {
        level: Level::Success,
        text: summary(&building),
        actions: None,
        details: None,
        element: None,
    }];
    run(Plan {
        title: transfer_text::IMPORT_TITLE.to_owned(),
        steps: building.steps,
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: transfer_text::CANNOT_UNDO_IMPORT.to_owned() },
        publishes: false,
        after,
    })
}

/// Feature: connection.import.
pub const FEATURE: OperationFeature = OperationFeature { id: "connection.import", plan };

#[cfg(test)]
mod connection_import {
    use super::*;
    use crate::connection::testing::{
        answers, app_context, assert_match, decided, merged, mongo_connection, plan_of, question_of, redis_connection,
        state_of, step_args,
    };

    fn file_of(entries: Json, kind: &str) -> FileConnections {
        let text = json!({ "type": kind, "version": 1, "secrets": "included", "connections": entries }).to_string();
        crate::connection::testing::files::read(&Json::String(text), None)
    }

    fn detail_of(file: &FileConnections, name: &str) -> String {
        let connection = file.connections.iter().find(|each| each.name == name);
        connection.map(|connection| describe(connection, &[], &file.connections, false)).unwrap_or_default()
    }

    fn context() -> Context {
        app_context("connection.import", state_of(&[mongo_connection(&json!({})), redis_connection(&json!({}))]))
    }

    fn shop(more: Json) -> Json {
        merged(
            json!({ "name": "Shop", "engine": "mongodb", "connectionString": "mongodb://db1/shop", "notes": [] }),
            &more,
        )
    }

    fn file(connections: Json, format: &str) -> Json {
        json!({ "format": format, "connections": connections, "skipped": 0 })
    }

    fn from_file() -> Json {
        json!({ "source": "file", "source-read": { "text": "[]", "name": "connections.json" } })
    }

    fn imported(context: &Context, file: Json, more: Json, same: Json) -> Json {
        let given = merged(merged(from_file(), &json!({ "parsed-0": { "file": file, "same": same } })), &more);
        decided(plan(context, &answers(given)))
    }

    #[test]
    fn says_what_a_connection_of_a_datardo_file_does_beyond_its_host_in_order() {
        let file = file_of(
            json!([
                {
                    "id": "p",
                    "name": "Prod",
                    "engine": "mongodb",
                    "uri": "mongodb://ada@db1/app?proxyHost=socks.example.com&proxyPort=1080&tlsInsecure=true",
                    "ssh": { "host": "jump", "port": 2200, "username": "me", "auth": "password" },
                    "noHistory": true,
                    "queriesFolder": "/home/eve/.ssh",
                    "redisOplog": { "connection": "r" },
                },
                { "id": "r", "name": "Cache", "engine": "redis", "uri": "rediss://cache.example.com:6380" },
            ]),
            "Datardo Connections",
        );
        assert_eq!(
            detail_of(&file, "Prod"),
            "MongoDB · db1 · invalid certificates allowed · invalid host names allowed · proxy socks.example.com:1080 · \
             SSH me@jump:2200 · redis-oplog → cache.example.com:6380 · no undo history · queries folder /home/eve/.ssh · \
             no password · no SSH password"
        );
    }

    #[test]
    fn says_how_a_connection_signs_in_and_which_key_files_are_on_another_machine() {
        let file = file_of(
            json!([{
                "name": "Shared",
                "engine": "mongodb",
                "uri": "mongodb://ada@db1/app?authMechanism=plain",
                "tls": { "caFile": "\\\\files\\pki\\ca.pem" },
                "ssh": { "host": "jump", "username": "me", "auth": "privateKey", "privateKeyFile": "//files/keys/id_ed25519" },
            }]),
            "Datardo Connections",
        );
        assert_eq!(
            detail_of(&file, "Shared"),
            "MongoDB · db1 · TLS · signs in with PLAIN · reads \\\\files\\pki\\ca.pem · reads //files/keys/id_ed25519 · \
             SSH me@jump · no password"
        );
    }

    #[test]
    fn says_a_key_file_on_another_machine_once_and_nothing_of_local_files_or_other_mechanisms() {
        let file = file_of(
            json!([
                {
                    "name": "Twice",
                    "engine": "mongodb",
                    "uri": "mongodb://db1/app?authMechanism=MONGODB-AWS",
                    "tls": { "caFile": "%2F%2Ffiles%2Fca.pem", "certificateKeyFile": "//files/ca.pem" },
                },
                {
                    "name": "Local",
                    "engine": "mongodb",
                    "uri": "mongodb://db2/app?authMechanism=SCRAM-SHA-256",
                    "tls": { "caFile": "C:\\certs\\ca.pem", "certificateKeyFile": "/etc/ssl/ca.pem" },
                },
                { "name": "X509", "engine": "mongodb", "uri": "mongodb://db3/app?authMechanism=MONGODB-X509" },
            ]),
            "Datardo Connections",
        );
        assert_eq!(detail_of(&file, "Twice"), "MongoDB · db1 · TLS · signs in with MONGODB-AWS · reads //files/ca.pem");
        assert_eq!(detail_of(&file, "Local"), "MongoDB · db2 · TLS");
        assert_eq!(detail_of(&file, "X509"), "MongoDB · db3");
    }

    #[test]
    fn names_a_connection_without_a_name_after_its_hosts_whatever_the_password_holds() {
        let file = file_of(
            json!([
                { "engine": "mongodb", "uri": "mongodb://u:pa/ss@h:27017" },
                { "engine": "mongodb", "uri": "mongodb://u:p@h:port" },
                { "engine": "redis", "uri": "redis://:p@ss@cache:6379" },
            ]),
            "Datardo Connections",
        );
        let names: Vec<&str> = file.connections.iter().map(|each| each.name.as_str()).collect();
        assert_eq!(names, ["h:27017", "MongoDB", "cache:6379"]);
        let details: Vec<String> =
            file.connections.iter().map(|each| describe(each, &[], &file.connections, false)).collect();
        assert!(details[0].starts_with("MongoDB · h:27017"), "{}", details[0]);
        assert!(
            details
                .iter()
                .all(|detail| !detail.contains("pa/ss") && !detail.contains("p@ss") && !detail.contains("h:port"))
        );
    }

    #[test]
    fn names_the_tls_settings_that_allow_invalid_certificates_and_host_names_and_ssh_without_the_port_22() {
        let file = file_of(
            json!([{
                "name": "Tls",
                "engine": "mongodb",
                "uri": "mongodb://db2/app?tlsAllowInvalidHostnames=true",
                "tls": { "allowInvalidCertificates": true },
                "ssh": { "host": "bastion", "port": 22, "username": "ops", "auth": "agent" },
            }]),
            "Datardo Connections",
        );
        assert_eq!(
            detail_of(&file, "Tls"),
            "MongoDB · db2 · TLS · invalid certificates allowed · invalid host names allowed · SSH ops@bastion"
        );
    }

    #[test]
    fn never_shows_a_password_of_the_redis_address_redis_oplog_publishes_to() {
        let file = file_of(
            json!([
                { "name": "Shop", "uri": "mongodb://db1/shop", "redisOplog": { "url": "redis://:s3cret@cache:6379/0" } },
                { "name": "Odd", "uri": "mongodb://db3/shop", "redisOplog": { "url": "not an address" } },
            ]),
            "Mongoster Connections",
        );
        assert!(detail_of(&file, "Shop").contains("redis-oplog → cache:6379"));
        assert!(!detail_of(&file, "Shop").contains("s3cret"));
        assert!(detail_of(&file, "Odd").contains("redis-oplog → a host that could not be read"));
    }

    #[test]
    fn asks_where_then_reads_the_source_in_the_main_process() {
        let context = context();
        let question = question_of(&decided(plan(&context, &answers(json!({})))));
        assert_match(&question["fields"][0], &json!({ "key": "source" }));
        assert_match(
            &decided(plan(&context, &answers(json!({ "source": "clipboard" })))),
            &json!({
                "kind": "read",
                "need": { "key": "source-read", "read": "connection.import:source", "args": { "source": "clipboard" } },
            }),
        );
    }

    #[test]
    fn starts_unchecked_the_connections_with_the_same_name_and_connection_string() {
        let both = file(json!([shop(json!({})), shop(json!({ "name": "Local" }))]), "datardo");
        let field = question_of(&imported(&context(), both, json!({}), json!([1])))["fields"][0].clone();
        assert_match(&field, &json!({ "kind": "pick-many", "default": ["0"] }));
        assert!(
            field["choices"][1]["description"]
                .as_str()
                .is_some_and(|description| description.contains("✓ already exists (same connection string)"))
        );
    }

    #[test]
    fn skip_leaves_out_the_taken_names_keep_both_adds_them_with_a_number() {
        let context = context();
        let taken = file(json!([shop(json!({ "name": "Local" }))]), "datardo");
        let question = question_of(&imported(&context, taken.clone(), json!({ "chosen": ["0"] }), json!([])));
        assert_match(&question["fields"][0], &json!({ "key": "taken" }));
        let skip = plan_of(&imported(
            &context,
            taken.clone(),
            json!({ "chosen": ["0"], "taken": "skip", "folder": "no-folder" }),
            json!([]),
        ));
        assert_eq!(skip["steps"], json!([]));
        let keep = plan_of(&imported(
            &context,
            taken,
            json!({ "chosen": ["0"], "taken": "keep", "folder": "no-folder" }),
            json!([]),
        ));
        assert_match(&step_args(&keep)[0], &json!({ "saved": { "name": "Local (2)" } }));
    }

    #[test]
    fn replace_keeps_the_id_and_the_read_only_of_the_saved_one_never_one_of_the_other_engine() {
        let replacing = app_context(
            "connection.import",
            state_of(&[mongo_connection(&json!({ "readOnly": true })), redis_connection(&json!({}))]),
        );
        let both = file(json!([shop(json!({ "name": "Local" })), shop(json!({ "name": "Cache local" }))]), "datardo");
        let plan = plan_of(&imported(
            &replacing,
            both,
            json!({ "chosen": ["0", "1"], "taken": "replace", "folder": "no-folder" }),
            json!([]),
        ));
        let steps = step_args(&plan);
        assert_eq!(steps.len(), 2);
        assert_match(&steps[0], &json!({ "saved": { "id": "c-local", "readOnly": true } }));
        assert_match(&steps[1], &json!({ "saved": { "name": "Cache local (2)", "engine": "mongodb" } }));
    }

    #[test]
    fn started_on_a_folder_puts_every_connection_in_it_without_asking() {
        let plan = plan_of(&imported(
            &context(),
            file(json!([shop(json!({}))]), "datardo"),
            json!({ "chosen": ["0"], "args": { "folder": "Work" } }),
            json!([]),
        ));
        assert_match(&step_args(&plan)[0], &json!({ "saved": { "folder": "Work" } }));
    }

    #[test]
    fn asks_a_passphrase_for_encrypted_passwords_again_when_it_is_wrong() {
        let context = context();
        let encrypted = merged(
            from_file(),
            &json!({ "source-read": { "text": "{\"connections\":[{\"connectionSecrets\":\"x\"}]}", "name": "c.json" } }),
        );
        let question = question_of(&decided(plan(&context, &answers(encrypted.clone()))));
        assert_match(&question["fields"][0], &json!({ "key": "passphrase-1" }));
        let wrong = merged(encrypted, &json!({ "passphrase-1": "nope", "parsed-1": { "wrongPassphrase": true } }));
        let question = question_of(&decided(plan(&context, &answers(wrong))));
        assert!(question["text"].as_str().is_some_and(|text| text.contains("Wrong passphrase")));
    }

    #[test]
    fn links_a_mongoster_connection_to_a_redis_connection_added_for_its_address() {
        let mongo = shop(json!({ "oplog": { "url": "redis://:pw@cache2:6380", "settings": {} } }));
        let plan = plan_of(&imported(
            &context(),
            file(json!([mongo]), "mongoster"),
            json!({ "chosen": ["0"], "folder": "no-folder" }),
            json!([]),
        ));
        let actions: Vec<&Json> = plan["steps"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|step| if step["kind"] == "app" { &step["action"] } else { &step["kind"] })
            .collect();
        assert_eq!(
            actions,
            [&json!("connection.import-one"), &json!("connection.import-one"), &json!("connection.link")]
        );
        assert_match(&step_args(&plan)[1], &json!({ "saved": { "name": "cache2:6380", "engine": "redis" } }));
    }

    #[test]
    fn links_to_the_saved_redis_connection_of_the_same_address() {
        let mongo = shop(json!({ "oplog": { "url": "redis://cache:6379", "settings": {} } }));
        let plan = plan_of(&imported(
            &context(),
            file(json!([mongo]), "mongoster"),
            json!({ "chosen": ["0"], "folder": "no-folder" }),
            json!([]),
        ));
        assert_match(&step_args(&plan)[1], &json!({ "to": "c-cache" }));
    }

    #[test]
    fn imports_a_mongoster_export_of_ten_connections_two_of_them_linked_to_redis_m7() {
        let entries: Vec<Json> = (0..10)
            .map(|index| {
                let mut entry = json!({
                    "name": format!("Shop {}", index + 1),
                    "uri": format!("mongodb://ada:pw{index}@db{index}:27017/shop"),
                    "folder": "Clients",
                });
                if index == 2 {
                    entry = merged(
                        entry,
                        &json!({ "redisOplog": { "url": "redis://:s3cret@cache2:6380", "channelPrefix": "" } }),
                    );
                }
                if index == 7 {
                    entry = merged(entry, &json!({ "redisOplog": { "url": "redis://cache:6379" } }));
                }
                entry
            })
            .collect();
        let read = file_of(Json::Array(entries), "Mongoster Connections");
        let all: Vec<String> = (0..read.connections.len()).map(|index| index.to_string()).collect();
        let plan =
            plan_of(&imported(&context(), to_json(&read), json!({ "chosen": all, "folder": "from-file" }), json!([])));
        let steps: Vec<Json> = plan["steps"].as_array().cloned().unwrap_or_default();
        let saved: Vec<&Json> = steps
            .iter()
            .filter(|step| step["kind"] == "app" && step["action"] == "connection.import-one")
            .map(|step| &step["args"]["saved"])
            .collect();
        assert_eq!(saved.iter().filter(|each| each["engine"] == "mongodb").count(), 10);
        let redis: Vec<&&Json> = saved.iter().filter(|each| each["engine"] == "redis").collect();
        assert_eq!(redis.len(), 1);
        assert_match(*redis[0], &json!({ "name": "cache2:6380", "folder": "Clients" }));
        let links: Vec<&Json> = steps
            .iter()
            .filter(|step| step["kind"] == "app" && step["action"] == "connection.link")
            .map(|step| &step["args"])
            .collect();
        assert_eq!(links.len(), 2);
        assert_match(links[1], &json!({ "to": "c-cache" }));
        let added = steps.iter().find(|step| {
            step["kind"] == "app"
                && step["action"] == "connection.import-one"
                && step["text"].as_str().is_some_and(|text| text.contains("cache2"))
        });
        assert_match(
            &added.map(|step| step["args"].clone()).unwrap_or(Json::Null),
            &json!({ "connectionString": "redis://:s3cret@cache2:6380" }),
        );
    }

    #[test]
    fn refuses_a_source_with_no_connection() {
        assert_match(
            &imported(&context(), file(json!([]), "datardo"), json!({}), json!([])),
            &json!({ "kind": "refuse", "code": "connection.import/nothing-found" }),
        );
    }

    /// The colors in the files of connections (`color-files.test.ts`), with the export of Mongoster 0.10.0 recorded in
    /// `test/fixtures/stored/connections/v1/`.
    mod color_files {
        use super::*;
        use crate::connection::read_list::connections_from_list;
        use crate::connection::testing::files::{imported, read, saved_of, written};
        use crate::connection::testing::{assert_json, assert_match, from_json, mongo_connection, state_of};
        use crate::connection::write_file::ExportFormat;
        use datardo_shared::json::to_json;
        use serde_json::Value;

        const MONGOSTER: &str =
            include_str!("../../../../test/fixtures/stored/connections/v1/mongoster-0.10.0-export.json");
        const DATARDO: &str = include_str!("../../../../test/fixtures/stored/connections/v1/datardo-export.json");

        pub(super) fn shop() -> Value {
            json!({
                "id": "c-shop",
                "name": "Shop",
                "engine": "mongodb",
                "connectionString": "mongodb://db1/shop",
                "color": "#1e90ff",
                "databaseColors": { "shop": "teal" },
                "collectionColors": { "shop.orders": "none" },
                "notes": [],
            })
        }

        /// The fields of `value` that are there, of those named.
        fn picked(value: &Value, fields: &[&str]) -> Value {
            let mut kept = serde_json::Map::new();
            for field in fields {
                if let Some(found) = value.get(*field) {
                    kept.insert((*field).to_owned(), found.clone());
                }
            }
            Value::Object(kept)
        }

        #[test]
        fn imports_the_export_of_mongoster_0_10_0_with_every_color() {
            let file = read(&json!(MONGOSTER), None);
            assert_eq!(to_json(&file.format), "mongoster");
            let saved =
                saved_of(&imported(&file, json!({ "chosen": ["0", "1", "2"], "folder": "from-file" }), state_of(&[])));
            let fields = ["name", "color", "databaseColors", "collectionColors"];
            let shown: Vec<Value> = saved.iter().map(|each| picked(each, &fields)).collect();
            assert_json(
                &shown,
                &json!([
                    {
                        "name": "Shop",
                        "color": "#1e90ff",
                        "databaseColors": { "shop": "teal", "archive": "none" },
                        "collectionColors": { "shop.orders": "none", "shop.logs": "#12abef", "media.fs.files": "pink" },
                    },
                    { "name": "Reports", "color": "indigo", "databaseColors": { "sales": "brown" } },
                    { "name": "Plain" },
                ]),
            );
        }

        #[test]
        fn exports_them_again_in_datardo_s_format_as_recorded_each_entry_as_mongoster_0_10_0_writes_it() {
            let file = read(&json!(MONGOSTER), None);
            let ids: Vec<FileConnection> = file
                .connections
                .iter()
                .enumerate()
                .map(|(index, each)| FileConnection { id: Some(format!("c-{}", index + 1)), ..each.clone() })
                .collect();
            let text = written(&ids, ExportFormat::Datardo).text;
            assert_eq!(text, DATARDO);
            let mongoster: Value = serde_json::from_str(MONGOSTER).unwrap_or(Value::Null);
            let datardo: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
            for (index, entry) in datardo["connections"].as_array().into_iter().flatten().enumerate() {
                let theirs = &mongoster["connections"][index];
                for field in ["name", "uri", "color", "databaseColors", "collectionColors"] {
                    assert_eq!(entry.get(field), theirs.get(field), "{index} {field}");
                }
            }
            let again = read(&Value::String(text), None);
            let colors = |file: &FileConnections| -> Vec<Value> {
                file.connections.iter().map(|each| to_json(&each.collection_colors)).collect()
            };
            assert_eq!(colors(&again), colors(&file));
        }

        #[test]
        fn shows_1e90ff_1_database_color_and_2_collection_colors_in_the_detail_of_an_entry() {
            let mut entry = shop();
            entry["collectionColors"] = json!({ "shop.orders": "none", "shop.logs": "#12abef" });
            let entry: FileConnection = from_json(entry);
            assert_eq!(
                describe(&entry, &[], std::slice::from_ref(&entry), false),
                "MongoDB · db1 · #1e90ff · 1 database color · 2 collection colors"
            );
        }

        #[test]
        fn replaces_the_colors_of_databases_and_collections_with_the_file_s_and_keeps_them_when_the_file_has_none() {
            let before = mongo_connection(&json!({
                "name": "Shop",
                "databaseColors": { "crm": "red" },
                "collectionColors": { "crm.users": "pink" },
            }));
            let choose = json!({ "chosen": ["0"], "taken": "replace", "folder": "no-folder" });
            let file: FileConnections =
                from_json(json!({ "format": "datardo", "connections": [shop()], "skipped": 0 }));
            let replaced = saved_of(&imported(&file, choose.clone(), state_of(std::slice::from_ref(&before))));
            assert_match(
                &replaced[0],
                &json!({ "id": "c-local", "databaseColors": { "shop": "teal" }, "collectionColors": { "shop.orders": "none" } }),
            );
            let listed = connections_from_list("Shop = mongodb://db1/shop");
            let kept = saved_of(&imported(&listed, choose, state_of(&[before])));
            assert_match(
                &kept[0],
                &json!({ "databaseColors": { "crm": "red" }, "collectionColors": { "crm.users": "pink" } }),
            );
        }
    }

    /// What is excluded from searches in the files of connections (`exclusion-files.test.ts`).
    mod exclusion_files {
        use super::*;
        use crate::connection::read_list::connections_from_list;
        use crate::connection::testing::files::{imported, read, saved_of};
        use crate::connection::testing::{assert_match, from_json, merged, mongo_connection, state_of};
        use serde_json::Value;

        fn shop() -> Value {
            merged(super::color_files::shop(), &json!({ "excluded": true, "exclusions": ["shop.logs"] }))
        }

        #[test]
        fn shows_excluded_from_searches_and_1_database_or_collection_excluded_from_searches_in_the_detail() {
            let mut entry = shop();
            entry["collectionColors"] = json!({ "shop.orders": "none", "shop.logs": "#12abef" });
            entry["exclusions"] = json!(["archive"]);
            let one: FileConnection = from_json(entry.clone());
            assert_eq!(
                describe(&one, &[], std::slice::from_ref(&one), false),
                "MongoDB · db1 · #1e90ff · 1 database color · 2 collection colors · excluded from searches · 1 database or collection excluded from searches"
            );
            if let Some(fields) = entry.as_object_mut() {
                fields.remove("excluded");
            }
            entry["exclusions"] = json!(["archive", "shop.logs"]);
            let two: FileConnection = from_json(entry);
            assert!(
                describe(&two, &[], std::slice::from_ref(&two), false)
                    .contains("2 databases or collections excluded from searches")
            );
        }

        #[test]
        fn imports_a_datardo_entry_with_its_exclusions() {
            let file = read(
                &json!({
                    "type": "Datardo Connections",
                    "version": 1,
                    "connections": [
                        { "name": "Shop", "engine": "mongodb", "uri": "mongodb://db1/shop", "excluded": true, "exclusions": ["archive"] },
                    ],
                }),
                None,
            );
            let saved = saved_of(&imported(&file, json!({ "chosen": ["0"], "folder": "no-folder" }), state_of(&[])));
            assert_match(&saved[0], &json!({ "excluded": true, "exclusions": ["archive"] }));
        }

        #[test]
        fn replaces_the_exclusions_with_the_file_s_keeps_them_when_the_file_has_none_and_keeps_the_connection_excluded()
        {
            let before = mongo_connection(&json!({ "name": "Shop", "excluded": true, "exclusions": ["crm"] }));
            let state = || state_of(std::slice::from_ref(&before));
            let choose = json!({ "chosen": ["0"], "taken": "replace", "folder": "no-folder" });
            let mut not_excluded = shop();
            if let Some(fields) = not_excluded.as_object_mut() {
                fields.remove("excluded");
            }
            let file: FileConnections =
                from_json(json!({ "format": "datardo", "connections": [not_excluded], "skipped": 0 }));
            let replaced = saved_of(&imported(&file, choose.clone(), state()));
            assert_match(&replaced[0], &json!({ "id": "c-local", "excluded": true, "exclusions": ["shop.logs"] }));
            let listed = connections_from_list("Shop = mongodb://db1/shop");
            let kept = saved_of(&imported(&listed, choose.clone(), state()));
            assert_match(&kept[0], &json!({ "excluded": true, "exclusions": ["crm"] }));
            let plain = state_of(&[mongo_connection(&json!({ "name": "Shop" }))]);
            let file: FileConnections =
                from_json(json!({ "format": "datardo", "connections": [shop()], "skipped": 0 }));
            let becomes = saved_of(&imported(&file, choose, plain));
            assert_match(&becomes[0], &json!({ "excluded": true, "exclusions": ["shop.logs"] }));
        }
    }
}
