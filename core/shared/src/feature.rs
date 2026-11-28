//! The feature contract in types (feature-contract.md): what a feature is given, what it returns, and the plan the
//! runner carries out. Every card of the catalog is a function of one of these shapes.
//!
//! A feature never reads the clock, the environment, a global or a server: what it needs is in its [`Context`], or it
//! asks for a read. It returns a [`Outcome`]; only the runner changes anything.

use crate::engine_request::{ConnectionRequest, RedisReply};
use crate::ids::{ConnectionId, FeatureId, Place, RefusalCode};
use crate::json::{Json, JsonObject};
use crate::question::Question;
use crate::state::AppState;
use crate::target::Target;
use crate::zone::LocalZone;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::sync::Arc;

/// The systems Datardo runs on.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum Platform {
    Windows,
    Macos,
    Linux,
}

/// Who started a feature: a person in the window, a tool of the MCP server, or a scheduled task.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum StartedBy {
    User,
    Mcp,
    Task,
}

/// The immutable snapshot a feature is given (feature-contract.md, "How a feature runs").
#[derive(Clone, Debug)]
pub struct Context {
    /// The feature being carried out.
    pub feature: FeatureId,
    /// The time, in milliseconds since 1970 (UTC).
    pub now: f64,
    /// The system Datardo runs on.
    pub platform: Platform,
    /// Who started it.
    pub started_by: StartedBy,
    /// Where the control that started it is, when a control did.
    pub place: Option<Place>,
    /// What the feature was started on.
    pub target: Target,
    /// The app's state when the feature was started, settings included.
    pub state: Arc<AppState>,
    /// The local time zone of the system, which the TypeScript core's `Date` read from its process.
    pub zone: LocalZone,
}

/// The answers to the questions and the results of the reads a feature asked for, by their keys. The arguments the
/// feature was started with are under `args`.
pub type Answers = JsonObject;

/// A read a feature asks for before it can decide: a Read feature's request, its result under `key`.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ReadNeed {
    /// The key its result comes back under.
    pub key: String,
    /// The Read feature.
    pub read: FeatureId,
    /// What the Read is started with.
    pub args: Json,
}

/// What a feature returns each time it is called (feature-contract.md, "The four kinds").
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Outcome {
    /// A question to the user; the answers come back by their fields' keys.
    Ask {
        /// The question.
        question: Question,
    },
    /// A read the feature needs.
    Read {
        /// The read.
        need: ReadNeed,
    },
    /// A refusal, with its code.
    Refuse {
        /// The code, written whole where it is raised.
        code: RefusalCode,
        /// What the user is shown.
        message: String,
    },
    /// A plan to run.
    Run {
        /// The plan.
        plan: Box<Plan>,
    },
}

/// How dangerous a plan is: what the runner asks before it runs it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Danger {
    /// It runs at once.
    None,
    /// A confirmation.
    Confirm {
        /// The text.
        text: String,
        /// The button.
        button: String,
    },
    /// A confirmation that asks for a name to be typed.
    Destructive {
        /// The text.
        text: String,
        /// The button.
        button: String,
        /// The name to type.
        name: String,
    },
}

/// What the undo history keeps before the steps, or why the plan cannot be undone.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Undo {
    /// What is kept.
    Keeps {
        /// What is kept.
        keeps: Json,
    },
    /// Why it cannot be undone.
    Cannot {
        /// Why.
        cannot: String,
    },
}

/// What happens when a step fails (D31): stop the plan, go on, or run other steps instead.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum OnFailure {
    /// The plan stops.
    Stop,
    /// The plan goes on.
    GoOn,
    /// Other steps run instead.
    Instead {
        /// The steps.
        steps: Vec<Step>,
        /// The codes of the errors this applies to; every error when `None`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        codes: Option<Vec<Json>>,
    },
}

/// A command to an engine. `writes` says whether it changes the deployment, which the read-only guard reads.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineStep {
    /// The text of the step, as `runner.step-text` writes it.
    pub text: String,
    /// What happens when it fails; the plan stops when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_failure: Option<OnFailure>,
    /// The title of the group of steps it belongs to; a failure stops its group only (D31).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// The connection.
    pub connection: ConnectionId,
    /// The request.
    pub request: crate::engine_request::EngineRequest,
    /// Whether it changes the deployment.
    pub writes: bool,
    /// Where its documents come from, when they are too many to be in the plan (`FedStep`): the feed's fields, at the
    /// step's own level as the TypeScript writes them; `None` for every other step.
    #[serde(flatten)]
    pub fed: Option<Box<crate::feed::StepFeed>>,
}

impl EngineStep {
    /// The step's connection and request.
    #[must_use]
    pub fn connection_request(&self) -> ConnectionRequest {
        ConnectionRequest { connection: self.connection.clone(), request: self.request.clone() }
    }
}

/// What a [`FileStep`] does.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[allow(missing_docs)]
pub enum FileAction {
    Write,
    Delete,
    CreateFolder,
    Rename,
}

/// What a file step writes: the name of a writer and its arguments.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct FileContent {
    /// The writer.
    pub writer: String,
    /// Its arguments.
    pub args: Json,
}

/// A change to a file the user chose.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileStep {
    /// The text of the step.
    pub text: String,
    /// What happens when it fails.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_failure: Option<OnFailure>,
    /// Its group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// A `rename` renames the file at `path`; the arguments of its `content` say the new name.
    pub action: FileAction,
    /// The file.
    pub path: String,
    /// What to write.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<FileContent>,
}

/// A change to Datardo's own data, or an action of the app: `save the connection Local`, `set the zoom to 110%`.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppStep {
    /// The text of the step.
    pub text: String,
    /// What happens when it fails.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_failure: Option<OnFailure>,
    /// Its group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// The name of the action the app carries out, `area.verb`: `window.set-zoom`.
    pub action: String,
    /// Its arguments.
    pub args: Json,
}

/// The only way a feature changes anything.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Step {
    /// A command to an engine.
    Engine(EngineStep),
    /// A change to a file.
    File(FileStep),
    /// An action of the app.
    App(AppStep),
}

impl Step {
    /// The text of the step.
    #[must_use]
    pub fn text(&self) -> &str {
        match self {
            Self::Engine(step) => &step.text,
            Self::File(step) => &step.text,
            Self::App(step) => &step.text,
        }
    }

    /// What happens when it fails.
    #[must_use]
    pub fn on_failure(&self) -> Option<&OnFailure> {
        match self {
            Self::Engine(step) => step.on_failure.as_ref(),
            Self::File(step) => step.on_failure.as_ref(),
            Self::App(step) => step.on_failure.as_ref(),
        }
    }

    /// The group it belongs to.
    #[must_use]
    pub fn group(&self) -> Option<&str> {
        match self {
            Self::Engine(step) => step.group.as_deref(),
            Self::File(step) => step.group.as_deref(),
            Self::App(step) => step.group.as_deref(),
        }
    }
}

/// A button of a notification: the feature it starts, on what, with what (`runner.notify`).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct NotificationAction {
    /// The text of the button: **Undo**, **Download**, **Reconnect**.
    pub label: String,
    /// The button's identifier, when its feature's card lists the place `@notification`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub element: Option<String>,
    /// The feature it starts.
    pub feature: FeatureId,
    /// On what.
    pub target: Target,
    /// With what.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Json>,
}

/// The level of a notification.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum Level {
    Info,
    Success,
    Warning,
    Error,
}

/// What the runner does once the steps have run, or once a read started by the user has answered.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum After {
    /// A notification.
    Notify {
        /// Its level.
        level: Level,
        /// Its text.
        text: String,
        /// Up to two buttons (`runner.notify`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        actions: Option<Vec<NotificationAction>>,
        /// What **Details** shows.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        details: Option<String>,
        /// The element the notification carries, when a feature draws it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        element: Option<String>,
    },
    /// Reads again what the open pages show.
    Refresh {
        /// Only the pages of this connection, when given.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        connection: Option<ConnectionId>,
    },
    /// Starts another feature on a target, with the arguments it is started with.
    Start {
        /// The feature.
        feature: FeatureId,
        /// The target.
        target: Target,
        /// The arguments.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        args: Option<Json>,
    },
    /// Copies a text.
    Copy {
        /// The text.
        text: String,
    },
    /// Shows a page of the app in the main island, at a part of it.
    Open {
        /// The page.
        page: String,
        /// The part of it.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<String>,
    },
    /// Writes a line in the Log and shows nothing.
    Log {
        /// The line.
        text: String,
    },
    /// Keeps a value until Datardo quits, in `state.runner.remembered`, under the identifier of a feature.
    Remember {
        /// The key.
        key: String,
        /// The value.
        value: Json,
    },
}

/// What a feature asks the runner to carry out (feature-contract.md, the interface Plan).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Plan {
    /// As the confirmation, the Log and the undo history show it.
    pub title: String,
    /// The steps.
    pub steps: Vec<Step>,
    /// What the runner asks first.
    pub danger: Danger,
    /// How much it touches, as the confirmation shows it: `3 documents`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub touches: Option<String>,
    /// What the undo history keeps.
    pub undo: Undo,
    /// For a write to MongoDB documents: whether redis-oplog hears of it.
    pub publishes: bool,
    /// What follows.
    pub after: Vec<After>,
}

/// A feature that cannot go on: an error the runner shows as **failed**, with its details. It is not a refusal (a
/// refusal is an [`Outcome`]): it is what a thrown error was in the TypeScript core.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Failure {
    /// What the user is shown.
    pub message: String,
    /// What **Details** shows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
}

impl Failure {
    /// A failure with its message.
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self { message: message.into(), details: None }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Failure {}

impl From<serde_json::Error> for Failure {
    fn from(error: serde_json::Error) -> Self {
        Self::new(error.to_string())
    }
}

/// What a feature function returns: its outcome, or a failure.
pub type Decided<T> = Result<T, Failure>;

/// An Operation: something the user does that changes something.
#[derive(Clone, Copy)]
pub struct OperationFeature {
    /// Its identifier.
    pub id: &'static str,
    /// Decides, from the context and what has been learned so far.
    pub plan: fn(&Context, &Answers) -> Decided<Outcome>,
}

/// What a request of a Read that fails does: end the whole read (the default), or be given to `parse` in its place
/// as [`Reply::Failed`], the server's message without secrets and its code, while the other requests go on.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FailedRequests {
    /// The read ends.
    #[default]
    EndTheRead,
    /// The failure is a reply.
    AreReplies,
}

/// What a Read sends: to an engine, or to Datardo's own data (an app read the app answers).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ReadRequest {
    /// Requests to engines.
    Engine {
        /// The requests, sent in order.
        requests: Vec<ConnectionRequest>,
        /// What a request that fails does.
        #[serde(rename = "failedRequests", default, skip_serializing_if = "Option::is_none")]
        failed_requests: Option<FailedRequests>,
    },
    /// A read of the app's own data.
    App {
        /// The action, `area.verb`.
        action: String,
        /// Its arguments.
        args: Json,
    },
}

/// What a Read's `request` returns: what to send, or an outcome instead (a refusal, a question, a read first).
#[derive(Clone, PartialEq, Debug)]
pub enum ReadStart {
    /// What to send.
    Request(ReadRequest),
    /// An outcome instead.
    Outcome(Outcome),
}

/// A reply given to a Read's `parse`, in the order of the requests.
#[derive(Clone, PartialEq, Debug)]
pub enum Reply {
    /// A reply of MongoDB, canonical Extended JSON.
    Mongo(Json),
    /// A reply of Redis.
    Redis(RedisReply),
    /// The answer of an app read.
    App(Json),
    /// A request that failed, when the Read asked for [`FailedRequests::AreReplies`].
    Failed {
        /// The server's message, without secrets.
        message: String,
        /// The server's error code, when it has one: a number (MongoDB's `13`) or a text.
        code: Option<Json>,
    },
}

impl Reply {
    /// The reply as the JSON the TypeScript `parse` was given.
    #[must_use]
    pub fn to_json(&self) -> Json {
        match self {
            Self::Mongo(json) | Self::App(json) => json.clone(),
            Self::Redis(reply) => crate::json::to_json(reply),
            Self::Failed { message, code: None } => serde_json::json!({ "kind": "error", "message": message }),
            Self::Failed { message, code: Some(code) } => {
                serde_json::json!({ "kind": "error", "message": message, "code": code })
            }
        }
    }
}

/// A Read: asks something and returns it, changing nothing.
#[derive(Clone, Copy)]
pub struct ReadFeature {
    /// Its identifier.
    pub id: &'static str,
    /// What to send, from the context and the arguments.
    pub request: fn(&Context, &Json) -> Decided<ReadStart>,
    /// The result, from the replies and the arguments. The result crosses the bridge as JSON.
    pub parse: fn(&[Reply], &Json) -> Decided<Json>,
    /// What follows when the user (not another feature) started the read.
    pub after: Option<fn(&Json, &Context) -> Vec<After>>,
}

/// What follows one call of a continuing read (D84): what it sends to the window, and what comes after.
#[derive(Clone, PartialEq, Debug)]
pub struct ReadStep {
    /// What is new since the call before, sent to the window now; `null` sends nothing (a call that only prepares the
    /// next, as the `TYPE` of each key a `SCAN` found).
    pub delta: Json,
    /// What comes after.
    pub next: ReadNext,
}

/// What comes after one call of a continuing read (D84).
#[derive(Clone, PartialEq, Debug)]
pub enum ReadNext {
    /// Another call at once, with these arguments.
    Continue(Json),
    /// The end of this run: a resume goes on with these arguments, with `resume: true` and those of the resume over
    /// them.
    Pause(Json),
    /// The end.
    End,
}

/// A Read whose page takes several calls: the runner makes them one after the other and sends what each gave, what is
/// new since the call before, to the window as it comes (D84). What the next call needs stays in its arguments.
#[derive(Clone, Copy)]
pub struct ContinuingRead {
    /// The Read of one call.
    pub read: ReadFeature,
    /// What a call sends and what follows it, from the context, its result and its arguments.
    pub next: fn(&Context, &Json, &Json) -> ReadStep,
}

/// A feature the runner can start by its identifier.
#[derive(Clone, Copy)]
pub enum RunnableFeature {
    /// An Operation.
    Operation(OperationFeature),
    /// A Read.
    Read(ReadFeature),
    /// A Read that goes on, call after call (D84).
    Continuing(ContinuingRead),
}

impl RunnableFeature {
    /// Its identifier.
    #[must_use]
    pub fn id(&self) -> &'static str {
        match self {
            Self::Operation(feature) => feature.id,
            Self::Read(feature) => feature.id,
            Self::Continuing(feature) => feature.read.id,
        }
    }
}

impl fmt::Debug for RunnableFeature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Operation(feature) => write!(f, "Operation({})", feature.id),
            Self::Read(feature) => write!(f, "Read({})", feature.id),
            Self::Continuing(feature) => write!(f, "Continuing({})", feature.read.id),
        }
    }
}

/// A refusal, with its code written whole where it is raised: `refuse("document.delete/read-only", …)` (R4.2).
#[must_use]
pub fn refuse(code: &str, message: impl Into<String>) -> Outcome {
    Outcome::Refuse { code: RefusalCode::from(code), message: message.into() }
}

/// A question to the user.
#[must_use]
pub fn ask(question: Question) -> Outcome {
    Outcome::Ask { question }
}

/// A read the feature needs, whose result comes back under `key`.
#[must_use]
pub fn need_read(key: &str, read: &str, args: Json) -> Outcome {
    Outcome::Read { need: ReadNeed { key: key.to_owned(), read: FeatureId::from(read), args } }
}

/// A plan to run.
#[must_use]
pub fn run(plan: Plan) -> Outcome {
    Outcome::Run { plan: Box::new(plan) }
}

/// The danger of a plan that runs at once.
pub const NO_DANGER: Danger = Danger::None;

/// The arguments a feature was started with: `answers.args`, or `null`.
#[must_use]
pub fn args_of(answers: &Answers) -> &Json {
    static NULL: Json = Json::Null;
    answers.get("args").unwrap_or(&NULL)
}

/// The answers so far, with the arguments the feature was started with under `args`.
#[must_use]
pub fn first_answers(args: Json) -> Answers {
    let mut answers = Answers::new();
    answers.insert("args".to_owned(), args);
    answers
}
