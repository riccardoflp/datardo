//! Ported from `src/features/saved-query/choose-folder.ts`
//! Feature: saved-query.choose-folder. Gives a MongoDB connection the folder where its saved queries *in the folder*
//! are files, or changes it. The folder chosen is the folder itself: files go to `<folder>/<database>/<collection>/`.
//! No file is moved or deleted. It is asked by `saved-query.save` and `saved-query.move` when the connection has no
//! queries folder, which then add its step to their own plans; and started from Go to for the current connection.
//!
//! The folder is asked in the system's folder dialog titled **Queries folder of Local**, which the main process opens
//! for the read `saved-query.choose-folder:dialog`, starting in the folder the connection has (or the user's home
//! folder, which only the main process knows); its answer comes back as `folder`, `null` when the dialog was closed.
//! A save first says why it needs a folder, with **Choose folder…**, which answers `saved-query.choose-folder: true`.

use super::text;
use super::types::{app_step, arguments_of, nothing_to_do};
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{
    After, Answers, AppStep, Context, Decided, Level, NO_DANGER, OperationFeature, Outcome, Plan, ReadFeature,
    ReadRequest, ReadStart, Reply, Step, Undo, ask, need_read, run,
};
use datardo_shared::js::js_trim;
use datardo_shared::json::Json;
use datardo_shared::question::Question;
use serde_json::json;

/// Who asks for the folder: a save or a move that needs one, or the user from Go to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FolderAsker {
    /// A save or a move.
    Save,
    /// The user, from Go to.
    Alone,
}

/// The read that opens the system's folder dialog and gives the folder chosen, or `null` when it was closed.
pub const FOLDER_DIALOG_READ: &str = "saved-query.choose-folder:dialog";

/// The app read the main process answers by opening the system's folder dialog.
pub const PICK_FOLDER_ACTION: &str = "saved-query.pick-folder";

/// The key under which **Choose folder…** answers the question a save asks first.
pub const INTRO_KEY: &str = "saved-query.choose-folder";

/// The question a save or a move asks first, when the connection has no queries folder: *Choose the queries folder of
/// Local.*, why, and **Choose folder…**, which opens the system's folder dialog.
#[must_use]
pub fn intro_question(connection: &ConnectionView) -> Question {
    Question {
        title: text::choose_folder::title(&connection.saved.name),
        text: Some(text::choose_folder::intro(&connection.saved.name)),
        button: text::choose_folder::BUTTON.to_owned(),
        fields: Vec::new(),
        element: Some("saved-query.choose-folder@dialog".to_owned()),
        about: None,
        key: Some(INTRO_KEY.to_owned()),
    }
}

/// The system's folder dialog, titled **Queries folder of Local**, starting in the folder the connection has.
#[must_use]
pub fn dialog_need(connection: &ConnectionView) -> Outcome {
    let current = connection.saved.queries_folder.as_deref().map_or("", js_trim);
    need_read(
        "folder",
        FOLDER_DIALOG_READ,
        json!({
            "title": text::choose_folder::title(&connection.saved.name),
            "start": if current.is_empty() { Json::Null } else { Json::from(current) },
        }),
    )
}

/// The folder the user chose, once the system's dialog answered with one.
#[must_use]
pub fn chosen_folder(answers: &Answers) -> Option<String> {
    let folder = js_trim(answers.get("folder")?.as_str()?);
    (!folder.is_empty()).then(|| folder.to_owned())
}

/// What choosing the folder needs next: the question a save asks first, then the system's dialog; `None` once the
/// dialog answered, with a folder ([`chosen_folder`]) or closed without one.
#[must_use]
pub fn folder_need(connection: &ConnectionView, answers: &Answers, asker: FolderAsker) -> Option<Outcome> {
    if answers.contains_key("folder") {
        return None;
    }
    Some(if asker == FolderAsker::Save && answers.get(INTRO_KEY) != Some(&Json::Bool(true)) {
        ask(intro_question(connection))
    } else {
        dialog_need(connection)
    })
}

/// `save the connection Local`, with its queries folder.
#[must_use]
pub fn folder_step(connection: &ConnectionView, folder: &str) -> AppStep {
    app_step(
        "saved-query.set-folder",
        json!({ "connection": connection.saved.id.as_str(), "queriesFolder": folder }),
        text::choose_folder::step(&connection.saved.name),
    )
}

/// *Queries saved in the folder go to C:\repo\.mongoster\queries.*
#[must_use]
pub fn chosen_notice(folder: &str) -> After {
    After::Notify {
        level: Level::Info,
        text: text::choose_folder::chosen(folder),
        actions: None,
        details: None,
        element: None,
    }
}

/// The connection: `args.connection`, the connection of the target, or the current connection.
fn connection_of<'a>(context: &'a Context, answers: &Answers) -> Option<&'a ConnectionView> {
    let id = match arguments_of(answers).get("connection") {
        Some(Json::String(named)) => Some(named.as_str()),
        _ => context.target.connection().or(context.state.nav.current.as_ref()).map(|id| id.as_str()),
    }?;
    context.state.connections.saved.iter().find(|each| each.saved.id.as_str() == id)
}

/// Feature: saved-query.choose-folder — the system's folder dialog, then `save the connection Local` with it.
///
/// # Errors
/// Never: the TypeScript throws nothing.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    let Some(connection) = connection_of(context, answers).filter(|each| each.saved.engine == EngineName::Mongodb)
    else {
        return Ok(nothing_to_do(text::choose_folder::PLAN_TITLE, text::choose_folder::CANNOT_UNDO));
    };
    if let Some(need) = folder_need(connection, answers, FolderAsker::Alone) {
        return Ok(need);
    }
    let Some(folder) = chosen_folder(answers) else {
        return Ok(nothing_to_do(text::choose_folder::PLAN_TITLE, text::choose_folder::CANNOT_UNDO));
    };
    Ok(run(Plan {
        title: text::choose_folder::PLAN_TITLE.to_owned(),
        steps: vec![Step::App(folder_step(connection, &folder))],
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::choose_folder::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: vec![chosen_notice(&folder)],
    }))
}

/// The feature, as the runner starts it.
pub const FEATURE: OperationFeature = OperationFeature { id: "saved-query.choose-folder", plan };

/// What the dialog read sends: the app read that opens the system's folder dialog.
///
/// # Errors
/// Never: the TypeScript throws nothing.
pub fn dialog_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::App { action: PICK_FOLDER_ACTION.to_owned(), args: args.clone() }))
}

/// The folder the dialog answered, or `null` when it was closed.
///
/// # Errors
/// Never: the TypeScript throws nothing.
pub fn dialog_parse(replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(match replies.first().map(Reply::to_json) {
        Some(Json::String(folder)) if !js_trim(&folder).is_empty() => Json::String(folder),
        _ => Json::Null,
    })
}

/// `saved-query.choose-folder:dialog`: the system's folder dialog, an app read that answers the folder, or `null`.
pub const DIALOG_FEATURE: ReadFeature =
    ReadFeature { id: FOLDER_DIALOG_READ, request: dialog_request, parse: dialog_parse, after: None };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod saved_query_choose_folder {
        use super::super::*;
        use crate::connection::testing::{assert_json, assert_match, redis_connection, state_of};
        use crate::saved_query::testing::{
            REPO_FOLDER, answers, app_args, context_on, context_on_local, plan_of, step_texts,
        };
        use datardo_shared::target::Target;

        #[test]
        fn asks_the_folder_in_the_dialog_titled_queries_folder_of_local_starting_in_the_folder_the_connection_has() {
            let outcome =
                plan(&context_on_local("saved-query.choose-folder"), &answers(json!({ "args": {} }))).unwrap();
            assert_match(
                &outcome,
                &json!({
                    "kind": "read",
                    "need": {
                        "key": "folder",
                        "read": "saved-query.choose-folder:dialog",
                        "args": { "title": "Queries folder of Local", "start": REPO_FOLDER },
                    },
                }),
            );
        }

        #[test]
        fn saves_the_connection_with_the_folder_chosen_the_folder_itself_and_says_where_queries_go() {
            let outcome = plan(
                &context_on_local("saved-query.choose-folder"),
                &answers(json!({ "args": {}, "folder": "C:\\repo\\.mongoster\\queries" })),
            )
            .unwrap();
            assert_eq!(step_texts(&outcome), ["save the connection Local"]);
            assert_eq!(
                app_args(&outcome, "saved-query.set-folder"),
                json!({ "connection": "c-local", "queriesFolder": REPO_FOLDER })
            );
            assert_json(
                &plan_of(&outcome).after,
                &json!([{
                    "kind": "notify",
                    "level": "info",
                    "text": "Queries saved in the folder go to C:\\repo\\.mongoster\\queries.",
                }]),
            );
            assert_json(&plan_of(&outcome).danger, &json!({ "kind": "none" }));
        }

        #[test]
        fn is_for_the_connection_named_or_the_current_one_and_only_for_mongodb() {
            let outcome = plan(
                &context_on_local("saved-query.choose-folder"),
                &answers(json!({ "args": { "connection": "c-prod" }, "folder": "D:\\q" })),
            )
            .unwrap();
            assert_eq!(
                app_args(&outcome, "saved-query.set-folder"),
                json!({ "connection": "c-prod", "queriesFolder": "D:\\q" })
            );
            let cache = redis_connection(&json!({}));
            let redis = Context {
                target: Target::Connection { connection: cache.saved.id.clone() },
                ..context_on("saved-query.choose-folder", "c-local", state_of(&[cache]))
            };
            let outcome = plan(&redis, &answers(json!({ "args": {}, "folder": "D:\\q" }))).unwrap();
            assert!(plan_of(&outcome).steps.is_empty());
        }
    }
}
