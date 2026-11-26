//! Ported from `src/features/key/delete-by-pattern.ts`
//! Feature: key.delete-by-pattern
//!
//! Deletes every key of a database that matches a pattern, and a type if one is chosen, however many they are. The
//! keys are counted first with `SCAN` as `key.scan` sends it, to the end (`key.delete-by-pattern:count`, which the app
//! carries out with [`after_count_page`]); a delete that can be recorded unlinks the names counted, one that cannot
//! scans again and unlinks what each reply returns. Never `KEYS`, `DEL` or `FLUSHDB`.

use super::delete_selected::keys_touched;
use super::pattern::EVERY_KEY;
use super::scan::{SCAN_COUNT, ScanPage, scan_command};
use super::text;
use super::types::{
    KeyName, KeysPlace, KnownType, TypeFilter, UndoNote, args_of, database_name, fields_of, hex_of, keys_kept,
    known_label, names_of_hex, needs, notify_success, place_of, read_only_message, refresh_after, steps_in_batches,
    text_at, type_filter_of, undo_limit, undo_note, undo_note_for,
};
use datardo_shared::engine_request::{EngineRequest, redis_command_bytes};
use datardo_shared::feature::{
    Answers, AppStep, Context, Danger, Decided, Outcome, Plan, ReadFeature, ReadRequest, ReadStart, Reply, Step, Undo,
    ask, need_read, refuse, run,
};
use datardo_shared::json::{Bytes, Json, JsonObject, js_number};
use datardo_shared::question::{Choice, Field, PickOne, Question, TextField, TextRule};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The identifier of the count, an app read the app carries out with `SCAN` to the end.
pub const COUNT_READ_ID: &str = "key.delete-by-pattern:count";

/// How many names one `UNLINK` holds (Datardo's choice).
pub const NAMES_PER_UNLINK: usize = 500;

/// What the count gives: the keys that match, their names when they are no more than the undo history keeps.
#[derive(Clone, PartialEq, Debug)]
pub struct PatternCount {
    /// The keys that match.
    pub found: f64,
    /// What `DBSIZE` answered when the count started.
    pub total: f64,
    /// Their names, when kept.
    pub names: Option<Vec<KeyName>>,
}

/// A count in progress, as the app folds the replies of `SCAN` into it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct CountProgress {
    /// The cursor of the last reply.
    pub cursor: String,
    /// The calls made.
    pub calls: usize,
    /// The keys found.
    pub found: usize,
    /// The names, kept while they are no more than `keepAtMost`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub names: Option<Vec<KeyName>>,
    /// Whether the cursor came back 0.
    pub complete: bool,
}

/// No call made: the names are kept from the start.
#[must_use]
pub fn count_start() -> CountProgress {
    CountProgress { cursor: "0".to_owned(), calls: 0, found: 0, names: Some(vec![]), complete: false }
}

/// The count after one more reply of `SCAN`: the names are dropped once there are more than `keep_at_most`.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn after_count_page(progress: &CountProgress, page: &ScanPage, keep_at_most: f64) -> CountProgress {
    let found = progress.found + page.keys.len();
    let names = progress.names.as_ref().filter(|_| found as f64 <= keep_at_most).map(|names| {
        let mut names = names.clone();
        names.extend(page.keys.iter().cloned());
        names
    });
    CountProgress { cursor: page.cursor.clone(), calls: progress.calls + 1, found, names, complete: page.cursor == "0" }
}

/// The work in progress of the count: *Counting the keys matching `session:*`: 1,200 found, about 40% scanned*.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn counting_text(pattern: &str, progress: &CountProgress, total: f64) -> String {
    let percent =
        if total == 0.0 { 100.0 } else { (((progress.calls * SCAN_COUNT * 100) as f64) / total).floor().min(100.0) };
    text::delete_by_pattern::counting(pattern, progress.found as f64, percent)
}

fn choice(value: &str, label: &str) -> Choice {
    Choice { value: value.to_owned(), label: label.to_owned(), description: None, color: None, element: None }
}

/// What the form asks with: the pattern as the tab sent it, or the namespace's, and the tab's type.
fn pattern_form(place: &KeysPlace, args: &JsonObject) -> Outcome {
    let pattern = text_at(args, "pattern").map_or_else(
        || place.namespace.as_ref().map_or_else(String::new, |namespace| format!("{namespace}*")),
        str::to_owned,
    );
    let mut choices = vec![choice("all", text::ALL_TYPES)];
    choices.extend(KnownType::ALL.iter().map(|type_| choice(type_.as_str(), known_label(*type_))));
    ask(Question {
        title: text::delete_by_pattern::form(&database_name(place.database)),
        text: None,
        button: text::delete_by_pattern::COUNT.to_owned(),
        fields: vec![
            Field::Text(TextField {
                key: "pattern".to_owned(),
                label: text::delete_by_pattern::PATTERN.to_owned(),
                default: Some(pattern),
                placeholder: None,
                secret: None,
                selection: None,
                rules: Some(vec![TextRule::NotEmpty { message: text::delete_by_pattern::EMPTY.to_owned() }]),
            }),
            Field::PickOne(PickOne {
                key: "type".to_owned(),
                label: text::delete_by_pattern::TYPE.to_owned(),
                choices,
                default: Some(type_filter_of(args.get("type")).as_str().to_owned()),
            }),
        ],
        element: None,
        about: None,
        key: None,
    })
}

/// The step of a delete that is not recorded: the scan again from cursor 0, and `UNLINK` after each reply. The app
/// carries out its action `key.unlink-scanned` with `{ connection, database, pattern, type }`.
#[must_use]
pub fn scan_and_unlink_step(place: &KeysPlace, pattern: &str, type_: TypeFilter) -> AppStep {
    let command = scan_command(pattern, type_, "0").iter().map(|word| Bytes::from_text(word)).collect();
    let request = EngineRequest::Redis(redis_command_bytes(place.database, command));
    let scan = crate::runner::step_text::step_text(crate::runner::step_text::StepToWrite::Engine(&request), None);
    AppStep {
        text: text::delete_by_pattern::scan_step(&scan),
        on_failure: None,
        group: None,
        action: "key.unlink-scanned".to_owned(),
        args: json!({
            "connection": place.connection_id().as_str(),
            "database": place.database,
            "pattern": pattern,
            "type": type_,
        }),
    }
}

/// What the delete is asked with: the pattern and the type.
struct Asked {
    pattern: String,
    type_: TypeFilter,
}

fn confirmation(place: &KeysPlace, asked: &Asked, count: &PatternCount, note: &UndoNote) -> String {
    let database = database_name(place.database);
    let connection = &place.connection.saved.name;
    let question = if asked.pattern == EVERY_KEY && asked.type_ == TypeFilter::All {
        text::delete_by_pattern::question_all(&database, connection)
    } else {
        text::delete_by_pattern::question(&asked.pattern, &database, connection)
    };
    let mut lines = vec![question, text::delete_by_pattern::match_(count.found, count.total, &database)];
    if !note.recorded {
        lines.push(text::delete_by_pattern::MATCHING_TOO.to_owned());
    }
    lines.push(note.line.clone());
    lines.join("\n")
}

fn delete_plan(context: &Context, place: &KeysPlace, asked: &Asked, count: PatternCount) -> Decided<Outcome> {
    let note = undo_note_for(context, place, count.found)?;
    let names = if note.recorded { count.names.clone() } else { None };
    let recorded = names.is_some();
    let steps: Vec<Step> = match &names {
        None => vec![Step::App(scan_and_unlink_step(place, &asked.pattern, asked.type_))],
        Some(names) => {
            steps_in_batches(place, "UNLINK", names, NAMES_PER_UNLINK).into_iter().map(Step::Engine).collect()
        }
    };
    Ok(run(Plan {
        title: text::delete_by_pattern::title(&asked.pattern),
        steps,
        danger: Danger::Destructive {
            text: confirmation(place, asked, &count, &UndoNote { recorded, line: note.line.clone() }),
            button: text::delete_by_pattern::button(count.found),
            name: asked.pattern.clone(),
        },
        touches: Some(keys_touched(count.found)),
        undo: match &names {
            None => Undo::Cannot { cannot: note.line },
            Some(names) => keys_kept(place.database, names),
        },
        publishes: false,
        after: vec![
            notify_success(
                text::delete_by_pattern::done(count.found, &asked.pattern, &database_name(place.database)),
                vec![],
            ),
            refresh_after(place),
        ],
    }))
}

/// Feature: key.delete-by-pattern — the form **Delete by pattern in db0** (what is typed is sent as it is), the count,
/// then the destructive confirmation, whose name to type is the pattern.
///
/// # Errors
/// When it was not started on a database of a Redis connection, or a setting is not declared.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let place = place_of(context, answers)
        .ok_or_else(|| needs("key.delete-by-pattern needs a database of a Redis connection."))?;
    if place.connection.saved.read_only {
        return Ok(refuse("key.delete-by-pattern/read-only", read_only_message(&place)));
    }
    let Some(pattern) = answers.get("pattern").and_then(Json::as_str) else {
        return Ok(pattern_form(&place, args_of(answers)));
    };
    let asked = Asked { pattern: pattern.to_owned(), type_: type_filter_of(answers.get("type")) };
    if asked.pattern.is_empty() {
        return Ok(refuse("key.delete-by-pattern/invalid", text::delete_by_pattern::EMPTY));
    }
    let Some(count) = count_of(answers.get("count")) else {
        let keep_at_most = if undo_note(context, &place, 0)?.recorded { undo_limit(context)? } else { 0.0 };
        return Ok(need_read(
            "count",
            COUNT_READ_ID,
            json!({
                "connection": place.connection_id().as_str(),
                "database": place.database,
                "pattern": asked.pattern,
                "type": asked.type_,
                "keepAtMost": js_number(keep_at_most),
            }),
        ));
    };
    if count.found == 0.0 {
        return Ok(refuse("key.delete-by-pattern/nothing", text::delete_by_pattern::nothing(&asked.pattern)));
    }
    delete_plan(context, &place, &asked, count)
}

/// The count as the read gave it: `{ found, total, names? }`, the names in hexadecimal.
#[must_use]
pub fn count_of(value: Option<&Json>) -> Option<PatternCount> {
    let fields = fields_of(value);
    let found = fields.get("found").and_then(Json::as_f64)?;
    Some(PatternCount {
        found,
        total: fields.get("total").and_then(Json::as_f64).unwrap_or(found),
        names: fields.get("names").filter(|names| names.is_array()).map(|names| names_of_hex(Some(names))),
    })
}

/// The count as the app answers it, the names in hexadecimal.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn count_result(progress: &CountProgress, total: f64) -> Json {
    let mut result = json!({ "found": progress.found, "total": js_number(total) });
    if let (Some(names), Some(fields)) = (&progress.names, result.as_object_mut()) {
        fields.insert(
            "names".to_owned(),
            Json::from(names.iter().map(|name| hex_of(name.as_slice())).collect::<Vec<_>>()),
        );
    }
    result
}

fn request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::App { action: "key.scan-all".to_owned(), args: args.clone() }))
}

/// The first reply, as the TypeScript's `replies[0]`.
pub(crate) fn first_reply(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(replies.first().map_or(Json::Null, Reply::to_json))
}

/// `key.delete-by-pattern:count`: an app read, `key.scan-all`, which scans to the end with **Cancel**.
pub const READ: ReadFeature = ReadFeature { id: COUNT_READ_ID, request, parse: first_reply, after: None };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::{assert_json, assert_match};
    use crate::key::pattern::matches;
    use crate::key::testing::{
        answers, cache_read_only, connected, key_context, key_context_in, name, on_database, on_database_of, plan_of,
        undo_names, words_of,
    };
    use crate::key::types::KnownType;

    fn context() -> Context {
        key_context("key.delete-by-pattern", on_database(0))
    }

    fn sessions(count: usize) -> Vec<String> {
        (0..count).map(|index| hex_of(name(&format!("session:{index}")).as_slice())).collect()
    }

    fn asked(more: Json) -> Answers {
        let mut all = answers(json!({ "pattern": "session:*", "type": "all" }));
        all.extend(answers(more));
        all
    }

    mod key_delete_by_pattern {
        use super::*;

        #[test]
        fn starts_the_form_with_the_pattern_the_tab_sent_orders() {
            assert_match(
                &plan(&context(), &answers(json!({ "args": { "pattern": "*orders*" } }))).unwrap(),
                &json!({
                    "kind": "ask",
                    "question": {
                        "title": "Delete by pattern in db0",
                        "fields": [{ "key": "pattern", "default": "*orders*" }, { "key": "type" }],
                    },
                }),
            );
            assert_match(
                &plan(&context(), &answers(json!({ "args": { "namespace": "orders:" } }))).unwrap(),
                &json!({ "question": { "fields": [{ "default": "orders:*" }, { "default": "all" }] } }),
            );
        }

        #[test]
        fn counts_what_is_typed_as_it_is_orders_matches_at_most_the_key_named_orders() {
            assert_json(
                &plan(&context(), &answers(json!({ "pattern": "orders", "type": "all" }))).unwrap(),
                &json!({
                    "kind": "read",
                    "need": {
                        "key": "count",
                        "read": "key.delete-by-pattern:count",
                        "args": {
                            "connection": "c-cache", "database": 0, "pattern": "orders", "type": "all", "keepAtMost": 10_000,
                        },
                    },
                }),
            );
            assert_eq!(scan_command("orders", TypeFilter::All, "0").join(" "), "SCAN 0 MATCH orders COUNT 500");
            assert!(matches("orders", "orders"));
            assert!(!matches("orders", "orders:1"));
        }

        #[test]
        fn confirms_1_832_keys_of_1_204_331_with_the_undo_the_pattern_to_type_and_the_button_delete_1_832_keys() {
            let count = json!({ "found": 1832, "total": 1_204_331, "names": sessions(1832) });
            let deleted = plan_of(&plan(&context(), &asked(json!({ "count": count }))).unwrap());
            assert_json(
                &deleted.danger,
                &json!({
                    "kind": "destructive",
                    "text": ([
                        "Delete every key matching `session:*` in db0 of Cache local?",
                        "1,832 keys match now, of 1,204,331 in db0.",
                        "It can be undone from the Undo history.",
                    ].join("\n")),
                    "button": "Delete 1,832 keys",
                    "name": "session:*",
                }),
            );
            assert_eq!(deleted.title, "Delete keys matching session:*");
        }

        #[test]
        fn sends_four_unlink_of_500_500_500_and_332_names_and_no_keys_del_or_flushdb() {
            let count = json!({ "found": 1832, "total": 1_204_331, "names": sessions(1832) });
            let steps = plan_of(&plan(&context(), &asked(json!({ "count": count }))).unwrap()).steps;
            assert_eq!(steps.iter().map(|step| words_of(step).len() - 1).collect::<Vec<_>>(), [500, 500, 500, 332]);
            assert_eq!(steps.iter().map(|step| words_of(step)[0].clone()).collect::<Vec<_>>(), ["UNLINK"; 4]);
        }

        #[test]
        fn cannot_be_undone_with_25_000_keys_and_scans_again_from_scan_0_match_session_count_500_with_unlink_after_each_reply()
         {
            let mut progress = count_start();
            for page in 0..50 {
                let keys = (0..500).map(|_| name(&format!("s{page}"))).collect();
                let cursor = if page == 49 { "0".to_owned() } else { (page + 1).to_string() };
                progress = after_count_page(&progress, &ScanPage { cursor, keys, total: None, exact: None }, 10_000.0);
            }
            assert_match(&progress, &json!({ "found": 25_000, "complete": true }));
            assert_eq!(progress.names, None);
            let count = count_result(&progress, 1_204_331.0);
            let deleted = plan_of(&plan(&context(), &asked(json!({ "count": count }))).unwrap());
            let Danger::Destructive { text, .. } = &deleted.danger else { panic!("not destructive") };
            assert_eq!(
                text.split('\n').collect::<Vec<_>>(),
                [
                    "Delete every key matching `session:*` in db0 of Cache local?",
                    "25,000 keys match now, of 1,204,331 in db0.",
                    "Keys that match when the delete runs are deleted too.",
                    "This can't be undone: the undo history keeps operations of up to 10,000 keys.",
                ]
            );
            assert_json(
                &deleted.undo,
                &json!({ "cannot": "This can't be undone: the undo history keeps operations of up to 10,000 keys." }),
            );
            assert_json(
                &deleted.steps,
                &json!([{
                    "kind": "app",
                    "action": "key.unlink-scanned",
                    "args": { "connection": "c-cache", "database": 0, "pattern": "session:*", "type": "all" },
                    "text": "SCAN 0 MATCH session:* COUNT 500, repeated with the cursor of each reply until it is 0, and after each reply UNLINK with the keys of that reply",
                }]),
            );
        }

        #[test]
        fn deletes_only_the_names_counted_when_recorded_so_a_key_created_after_the_count_stays() {
            let names = [hex_of(b"session:1"), hex_of(b"session:2")];
            let count = json!({ "found": 2, "total": 10, "names": names });
            let steps = plan_of(&plan(&context(), &asked(json!({ "count": count }))).unwrap()).steps;
            assert_eq!(steps.iter().map(Step::text).collect::<Vec<_>>(), ["UNLINK session:1 session:2"]);
        }

        #[test]
        fn counts_with_type_hash_when_hash_is_chosen_so_a_string_session_1_is_not_deleted() {
            assert_match(
                &plan(&context(), &answers(json!({ "pattern": "session:*", "type": "hash" }))).unwrap(),
                &json!({ "need": { "args": { "type": "hash" } } }),
            );
            assert_eq!(
                scan_command("session:*", TypeFilter::Of(KnownType::Hash), "0").join(" "),
                "SCAN 0 MATCH session:* TYPE hash COUNT 500"
            );
        }

        #[test]
        fn keeps_the_1_832_keys_for_the_undo() {
            let count = json!({ "found": 1832, "total": 1_204_331, "names": sessions(1832) });
            assert_json(
                &plan_of(&plan(&context(), &asked(json!({ "count": count }))).unwrap()).undo,
                &json!({ "keeps": { "kind": "keys", "database": 0, "keys": undo_names(&sessions(1832)) } }),
            );
        }

        #[test]
        fn says_no_keys_match_session_when_nothing_matches_a_cancelled_count_gives_no_count_and_deletes_nothing() {
            assert_json(
                &plan(&context(), &asked(json!({ "count": { "found": 0, "total": 10 } }))).unwrap(),
                &json!({
                    "kind": "refuse",
                    "code": "key.delete-by-pattern/nothing",
                    "message": "No keys match `session:*`: nothing to delete.",
                }),
            );
            assert!(matches!(plan(&context(), &asked(json!({ "count": null }))).unwrap(), Outcome::Read { .. }));
        }

        #[test]
        fn asks_every_key_of_db0_of_cache_local_with_the_pattern_and_no_type() {
            let count = json!({ "found": 2, "total": 2, "names": [hex_of(b"a"), hex_of(b"b")] });
            let deleted =
                plan_of(&plan(&context(), &answers(json!({ "pattern": "*", "type": "all", "count": count }))).unwrap());
            let Danger::Destructive { text, .. } = &deleted.danger else { panic!("not destructive") };
            assert!(text.starts_with("Delete every key of db0 of Cache local?\n"), "{text}");
        }

        #[test]
        fn refuses_an_empty_pattern_and_on_a_read_only_connection() {
            assert_match(
                &plan(&context(), &answers(json!({ "pattern": "", "type": "all" }))).unwrap(),
                &json!({ "code": "key.delete-by-pattern/invalid", "message": "Enter a pattern, for example session:*." }),
            );
            let read_only = cache_read_only();
            let context = key_context_in(
                "key.delete-by-pattern",
                on_database_of(0, &read_only),
                connected(&read_only, "7.4.1", vec![]),
            );
            assert_match(
                &plan(&context, &Answers::new()).unwrap(),
                &json!({ "code": "key.delete-by-pattern/read-only" }),
            );
        }

        #[test]
        fn says_how_the_count_goes_on_the_status_line() {
            let progress =
                CountProgress { cursor: "9".to_owned(), calls: 2, found: 1200, names: None, complete: false };
            assert_eq!(
                counting_text("session:*", &progress, 2500.0),
                "Counting the keys matching `session:*`: 1,200 found, about 40% scanned"
            );
        }
    }
}
