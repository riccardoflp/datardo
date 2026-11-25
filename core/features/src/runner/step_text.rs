//! Ported from `src/features/runner/step-text.ts`
//! Feature: runner.step-text
//!
//! The one text of a step: what the confirmation shows, what the Log records, what a test compares. MongoDB steps are
//! written as mongosh calls, Redis steps as a command line; long values and lists are cut, and secrets are `***`. The
//! step that is sent is never cut.

use crate::console::secret_arguments::secret_arguments;
use datardo_shared::engine_request::{EngineRequest, MongoRequest, RedisRequest};
use datardo_shared::feature::{FileAction, Step};
use datardo_shared::json::{Bytes, Json};
use datardo_shared::mongosh_value::{Shortening, mongosh_value};
use datardo_shared::target::Target;
use datardo_shared::text_units::{cut_units, group_thousands};
use datardo_shared::utf8::character_length;
use std::collections::HashSet;

/// A value is cut after 200 characters (Datardo's choice).
pub const LONGEST_VALUE: usize = 200;

/// A list shows its first 10 documents or arguments (Datardo's choice).
pub const LONGEST_LIST: usize = 10;

/// What a secret is written as.
pub const MASKED: &str = "***";

/// A step whose text is to be written: an engine or a file step, or an app step, whose text is its own sentence.
#[derive(Clone, Copy, Debug)]
pub enum StepToWrite<'a> {
    /// A request to an engine.
    Engine(&'a EngineRequest),
    /// A change to a file.
    File {
        /// What it does.
        action: FileAction,
        /// The file.
        path: &'a str,
    },
    /// An action of the app, with its own sentence.
    App {
        /// The sentence.
        text: &'a str,
    },
}

impl<'a> StepToWrite<'a> {
    /// The step to write of a step of a plan.
    #[must_use]
    pub fn of(step: &'a Step) -> Self {
        match step {
            Step::Engine(step) => Self::Engine(&step.request),
            Step::File(step) => Self::File { action: step.action, path: &step.path },
            Step::App(step) => Self::App { text: &step.text },
        }
    }
}

/// Feature: runner.step-text. The text of a step; `target` is the plan's, whose database is left out of the text.
#[must_use]
pub fn step_text(step: StepToWrite<'_>, target: Option<&Target>) -> String {
    match step {
        StepToWrite::Engine(EngineRequest::Mongodb(request)) => mongo_text(request, database_of(target)),
        StepToWrite::Engine(EngineRequest::Redis(request)) => redis_text(&request.command),
        StepToWrite::File { action, path } => format!("{} {path}", file_verb(action)),
        StepToWrite::App { text } => text.to_owned(),
    }
}

/// The text of a step of a plan, as [`step_text`] writes it.
#[must_use]
pub fn text_of_step(step: &Step, target: Option<&Target>) -> String {
    step_text(StepToWrite::of(step), target)
}

fn database_of(target: Option<&Target>) -> Option<&str> {
    match target {
        Some(Target::Database { database, .. } | Target::Collection { database, .. }) => Some(database),
        _ => None,
    }
}

fn file_verb(action: FileAction) -> &'static str {
    match action {
        FileAction::Write => "write",
        FileAction::Delete => "delete",
        FileAction::CreateFolder => "create folder",
        FileAction::Rename => "rename",
    }
}

const SHORTENING: Shortening = Shortening { longest_value: LONGEST_VALUE, longest_list: LONGEST_LIST };

/// A text as `JSON.stringify` writes it.
fn quoted(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_default()
}

/// `db.orders.deleteOne({ _id: 7 })`, with `db.getSiblingDB("other")` for a database that is not the target's.
fn mongo_text(request: &MongoRequest, target_database: Option<&str>) -> String {
    let database = if Some(request.database.as_str()) == target_database {
        "db".to_owned()
    } else {
        format!("db.getSiblingDB({})", quoted(&request.database))
    };
    let on = match &request.collection {
        None => database,
        Some(collection) => format!("{database}{}", collection_part(collection)),
    };
    let args: Vec<String> =
        without_secrets(request).iter().map(|argument| mongosh_value(argument, SHORTENING)).collect();
    format!("{on}.{}({})", request.method, list_text(&args))
}

/// Whether a name is written as a property of `db`: `^[A-Za-z_$][\w$]*$`.
fn is_identifier(name: &str) -> bool {
    let mut characters = name.chars();
    characters.next().is_some_and(|first| first.is_ascii_alphabetic() || first == '_' || first == '$')
        && characters.all(|next| next.is_ascii_alphanumeric() || next == '_' || next == '$')
}

fn collection_part(collection: &str) -> String {
    if is_identifier(collection) { format!(".{collection}") } else { format!(".getCollection({})", quoted(collection)) }
}

const USER_METHODS: [&str; 2] = ["createUser", "updateUser"];

/// `pwd` of `createUser` and `updateUser`, as methods or as commands, is `***`.
fn without_secrets(request: &MongoRequest) -> Vec<Json> {
    let is_user_call = USER_METHODS.contains(&request.method.as_str())
        || (request.method == "runCommand" && request.arguments.iter().any(names_user_command));
    if is_user_call { request.arguments.iter().map(mask_password).collect() } else { request.arguments.clone() }
}

fn names_user_command(argument: &Json) -> bool {
    argument.as_object().is_some_and(|object| object.keys().any(|key| USER_METHODS.contains(&key.as_str())))
}

fn mask_password(argument: &Json) -> Json {
    match argument {
        Json::Object(object) if object.contains_key("pwd") => Json::Object(
            object
                .iter()
                .map(|(key, value)| (key.clone(), if key == "pwd" { Json::from(MASKED) } else { value.clone() }))
                .collect(),
        ),
        _ => argument.clone(),
    }
}

/// The items of a list, the first 10 and `… and 990 more` after them.
fn list_text(items: &[String]) -> String {
    if items.len() <= LONGEST_LIST {
        return items.join(", ");
    }
    let first = items.get(..LONGEST_LIST).unwrap_or_default();
    #[allow(clippy::cast_precision_loss)]
    let more = group_thousands((items.len() - LONGEST_LIST) as f64);
    format!("{}, … and {more} more", first.join(", "))
}

/// `SET "user 7" "a\x00b" KEEPTTL`, with the secrets console.secret-arguments finds as `***`.
fn redis_text(command: &[Bytes]) -> String {
    let secret: HashSet<usize> = secret_arguments(command).into_iter().collect();
    let words: Vec<String> = command
        .iter()
        .enumerate()
        .map(|(index, word)| if secret.contains(&index) { MASKED.to_owned() } else { redis_word(word.as_slice()) })
        .collect();
    let Some((name, args)) = words.split_first() else {
        return String::new();
    };
    // TypeScript joins the list with `, ` and then turns every `, ` into a space, also inside an argument.
    if args.is_empty() { name.clone() } else { format!("{name} {}", list_text(args).replace(", ", " ")) }
}

/// A Redis command written as one line, as the text of its step: an argument with a space, a quote or a byte that is
/// not printable in double quotes, so that `console.parse-line` reads it back; its secrets as `***`.
#[must_use]
pub fn command_line(command: &[Bytes]) -> String {
    redis_text(command)
}

/// The text of a Redis request, as its step writes it.
#[must_use]
pub fn redis_request_text(request: &RedisRequest) -> String {
    redis_text(&request.command)
}

/// One argument of a command line: as is, or in double quotes with `\"`, `\\` and `\xNN`.
fn redis_word(word: &[u8]) -> String {
    let units = byte_units(word);
    let quoted =
        units.is_empty() || units.iter().any(|unit| unit.encode_utf16().count() > 1 || unit == " " || unit == "'");
    let cut = cut_units(&units, LONGEST_VALUE);
    if quoted { format!("\"{}\"{}", cut.text, cut.more) } else { format!("{}{}", cut.text, cut.more) }
}

/// The bytes as units of text that are never split: a printable character (a whole UTF-8 sequence), an escape of a
/// quote or a backslash, or `\xNN` for a byte that is not printable.
fn byte_units(bytes: &[u8]) -> Vec<String> {
    let mut units = Vec::new();
    let mut index = 0;
    while let Some(&byte) = bytes.get(index) {
        let length = sequence_length(bytes, index);
        let character = if length == 0 {
            None
        } else {
            bytes.get(index..index + length).and_then(|sequence| std::str::from_utf8(sequence).ok())
        };
        match character {
            None => {
                units.push(format!("\\x{byte:02x}"));
                index += 1;
            }
            Some("\"") => {
                units.push("\\\"".to_owned());
                index += length;
            }
            Some("\\") => {
                units.push("\\\\".to_owned());
                index += length;
            }
            Some(character) => {
                units.push(character.to_owned());
                index += length;
            }
        }
    }
    units
}

/// The length of the printable UTF-8 character at `index`, or 0 for a byte to escape.
fn sequence_length(bytes: &[u8], index: usize) -> usize {
    let first = bytes.get(index).copied().unwrap_or(0);
    if (0x20..0x7f).contains(&first) {
        return 1;
    }
    if first < 0x80 {
        return 0;
    }
    // A sequence TypeScript's decoder turns into U+FFFD, or into several characters, is never printable: only a
    // strictly valid sequence can be.
    let length = character_length(bytes, index);
    let printable = bytes
        .get(index..index + length)
        .and_then(|sequence| std::str::from_utf8(sequence).ok())
        .and_then(|text| text.chars().next())
        .is_some_and(is_printable);
    if length > 1 && printable { length } else { 0 }
}

/// Whether a character is of the categories `\p{L}`, `\p{M}`, `\p{N}`, `\p{P}`, `\p{S}` or `\p{Zs}`: not a control
/// (`Cc`), a format character (`Cf`), a separator of lines or paragraphs (`Zl`, `Zp`), a private use, a surrogate,
/// a noncharacter or U+FFFD. Without the tables of Unicode, a code point not assigned yet counts as printable.
fn is_printable(character: char) -> bool {
    let code = u32::from(character);
    let format = matches!(
        code,
        0x00AD
            | 0x0600..=0x0605
            | 0x061C
            | 0x06DD
            | 0x070F
            | 0x0890..=0x0891
            | 0x08E2
            | 0x180E
            | 0x200B..=0x200F
            | 0x202A..=0x202E
            | 0x2060..=0x2064
            | 0x2066..=0x206F
            | 0xFEFF
            | 0xFFF9..=0xFFFB
            | 0x110BD
            | 0x110CD
            | 0x13430..=0x1343F
            | 0x1BCA0..=0x1BCA3
            | 0x1D173..=0x1D17A
            | 0xE0001
            | 0xE0020..=0xE007F
    );
    let separator = code == 0x2028 || code == 0x2029;
    let private = matches!(code, 0xE000..=0xF8FF | 0xF_0000..=0xF_FFFD | 0x10_0000..=0x10_FFFD);
    let noncharacter = (0xFDD0..=0xFDEF).contains(&code) || code & 0xFFFE == 0xFFFE;
    !(character.is_control() || format || separator || private || noncharacter || code == 0xFFFD)
}

#[cfg(test)]
mod tests {
    use super::*;
    use datardo_shared::engine_request::RedisRequest;
    use datardo_shared::ids::ConnectionId;
    use serde_json::json;

    fn orders() -> Target {
        Target::Collection {
            connection: ConnectionId::from("local"),
            database: "shop".into(),
            collection: "orders".into(),
        }
    }

    fn mongo(method: &str, arguments: Vec<Json>, collection: Option<&str>, database: &str) -> EngineRequest {
        EngineRequest::Mongodb(MongoRequest {
            database: database.into(),
            collection: collection.map(str::to_owned),
            method: method.into(),
            arguments,
            limit: None,
            time_limit_ms: None,
            session: None,
        })
    }

    fn on_orders(method: &str, arguments: Vec<Json>) -> EngineRequest {
        mongo(method, arguments, Some("orders"), "shop")
    }

    fn redis(words: &[&[u8]]) -> EngineRequest {
        EngineRequest::Redis(RedisRequest {
            database: 0,
            command: words.iter().map(|word| Bytes(word.to_vec())).collect(),
            time_limit_ms: None,
        })
    }

    fn text(request: &EngineRequest, target: Option<&Target>) -> String {
        step_text(StepToWrite::Engine(request), target)
    }

    mod runner_step_text {
        use super::*;

        #[test]
        fn writes_the_examples_of_its_card_exactly() {
            let update =
                on_orders("updateMany", vec![json!({ "status": "new" }), json!({ "$set": { "status": "paid" } })]);
            assert_eq!(
                text(&update, Some(&orders())),
                "db.orders.updateMany({ status: \"new\" }, { $set: { status: \"paid\" } })"
            );
            assert_eq!(text(&redis(&[b"DEL", b"orders:42"]), None), "DEL orders:42");
            assert_eq!(text(&redis(&[b"AUTH", b"app", b"s3cret"]), None), "AUTH app ***");
            let create =
                mongo("createUser", vec![json!({ "user": "app", "pwd": "s3cret", "roles": ["read"] })], None, "shop");
            assert_eq!(
                text(&create, Some(&orders())),
                "db.createUser({ user: \"app\", pwd: \"***\", roles: [\"read\"] })"
            );
        }

        #[test]
        fn writes_values_in_mongosh_syntax_and_another_database_with_get_sibling_db() {
            let remove = on_orders("deleteOne", vec![json!({ "_id": { "$oid": "65f1c0ffee0000000000a2c1" } })]);
            assert_eq!(
                text(&remove, Some(&orders())),
                "db.orders.deleteOne({ _id: ObjectId(\"65f1c0ffee0000000000a2c1\") })"
            );
            assert_eq!(
                text(&mongo("drop", vec![], Some("orders"), "other"), Some(&orders())),
                "db.getSiblingDB(\"other\").orders.drop()"
            );
            let typed = on_orders(
                "insertOne",
                vec![json!({
                    "at": { "$date": { "$numberLong": "0" } },
                    "n": { "$numberLong": "5" },
                    "d": { "$numberDecimal": "1.5" },
                    "i": 3
                })],
            );
            assert_eq!(
                text(&typed, Some(&orders())),
                "db.orders.insertOne({ at: ISODate(\"1970-01-01T00:00:00.000Z\"), n: Long(\"5\"), d: Decimal128(\"1.5\"), i: 3 })"
            );
        }

        #[test]
        fn quotes_a_redis_argument_with_a_space_a_quote_or_a_byte_that_is_not_printable() {
            assert_eq!(
                text(&redis(&[b"SET", b"user 7", &[0x61, 0x00, 0x62], b"KEEPTTL"]), None),
                "SET \"user 7\" \"a\\x00b\" KEEPTTL"
            );
            assert_eq!(
                text(&redis(&[b"SET", b"say \"hi\"", b"back\\slash"]), None),
                "SET \"say \\\"hi\\\"\" \"back\\\\slash\""
            );
            assert_eq!(text(&redis(&[b"SET", b"k", "café".as_bytes()]), None), "SET k café");
        }

        #[test]
        fn writes_no_secret_for_every_kind_of_step() {
            let requests = [
                redis(&[b"AUTH", b"s3cret"]),
                redis(&[b"AUTH", b"app", b"s3cret"]),
                redis(&[b"HELLO", b"3", b"AUTH", b"app", b"s3cret"]),
                redis(&[b"MIGRATE", b"h", b"6379", b"", b"0", b"5000", b"AUTH", b"s3cret", b"KEYS", b"a"]),
                redis(&[b"MIGRATE", b"h", b"6379", b"", b"0", b"5000", b"AUTH2", b"app", b"s3cret", b"KEYS", b"a"]),
                redis(&[b"CONFIG", b"SET", b"requirepass", b"s3cret"]),
                redis(&[b"CONFIG", b"SET", b"masterauth", b"s3cret", b"maxmemory", b"10mb"]),
                redis(&[b"CONFIG", b"SET", b"masteruser-password", b"s3cret"]),
                redis(&[b"ACL", b"SETUSER", b"app", b"on", b">s3cret", b"~*"]),
                mongo("createUser", vec![json!({ "user": "app", "pwd": "s3cret", "roles": [] })], None, "shop"),
                mongo("updateUser", vec![json!("app"), json!({ "pwd": "s3cret" })], None, "shop"),
                mongo("runCommand", vec![json!({ "createUser": "app", "pwd": "s3cret", "roles": [] })], None, "shop"),
            ];
            for request in &requests {
                assert!(!text(request, Some(&orders())).contains("s3cret"));
            }
            let file = StepToWrite::File { action: FileAction::Write, path: "C:\\backups\\shop.agz" };
            assert!(!step_text(file, Some(&orders())).contains("s3cret"));
            let app = StepToWrite::App { text: "save the connection Local" };
            assert!(!step_text(app, Some(&orders())).contains("s3cret"));
            assert_eq!(text(&redis(&[b"HELLO", b"3", b"AUTH", b"app", b"s3cret"]), None), "HELLO 3 AUTH app ***");
            assert_eq!(
                text(&redis(&[b"CONFIG", b"SET", b"masterauth", b"s3cret", b"maxmemory", b"10mb"]), None),
                "CONFIG SET masterauth *** maxmemory 10mb"
            );
        }

        #[test]
        fn writes_file_steps_and_app_steps() {
            assert_eq!(
                step_text(StepToWrite::File { action: FileAction::Write, path: "C:\\backups\\shop.agz" }, None),
                "write C:\\backups\\shop.agz"
            );
            assert_eq!(
                step_text(StepToWrite::File { action: FileAction::CreateFolder, path: "/tmp/out" }, None),
                "create folder /tmp/out"
            );
            assert_eq!(
                step_text(StepToWrite::App { text: "save the connection Local" }, None),
                "save the connection Local"
            );
        }

        #[test]
        fn cuts_a_long_value_and_a_long_list_and_never_the_same_step_differently() {
            let long = "a".repeat(2004);
            assert_eq!(
                text(&redis(&[b"SET", b"k", long.as_bytes()]), None),
                format!("SET k {}… (1,804 more)", "a".repeat(200))
            );
            let documents: Vec<Json> = (0..1000).map(|index| json!({ "i": index })).collect();
            let insert = on_orders("insertMany", vec![Json::Array(documents)]);
            let written = text(&insert, Some(&orders()));
            assert!(written.ends_with("{ i: 9 }, … and 990 more])"));
            assert_eq!(text(&insert, Some(&orders())), written);
        }

        #[test]
        fn never_splits_an_escape_or_a_character_of_several_bytes() {
            let escapes = vec![0x01_u8; 300];
            assert_eq!(
                text(&redis(&[b"SET", b"k", &escapes]), None),
                format!("SET k \"{}\"… (100 more)", "\\x01".repeat(200))
            );
            let accents = "é".repeat(250);
            assert_eq!(
                text(&redis(&[b"SET", b"k", accents.as_bytes()]), None),
                format!("SET k {}… (50 more)", "é".repeat(200))
            );
            let emoji = on_orders("insertOne", vec![json!({ "s": "😀".repeat(201) })]);
            assert_eq!(
                text(&emoji, Some(&orders())),
                format!("db.orders.insertOne({{ s: \"{}\"… (1 more) }})", "😀".repeat(200))
            );
        }
    }
}
