//! The run of a script in QuickJS (`playground.run`, `playground.runtime`, D78): a fresh runtime and context for each
//! run, into which the runtime of the playground (`runtime/runtime.js`, the TypeScript of `src/main/playground` bundled
//! by `scripts/build-playground-runtime.mjs`) is loaded, then the script, which the runtime rewrites first
//! (`playground.rewrite`: the core parses no JavaScript; a text that does not parse ends the run with its syntax
//! error, on the line of the script). The context has the names of the
//! runtime and of the language, and nothing else: no module loader, no file, no timer, no network, which QuickJS has
//! none of unless they are given. Each call to the database is a message to the core through a [`Channel`]; the
//! script ends with its value, or its error and line.
//!
//! The context is not what keeps the script from the system: the process is, which is given nothing but these
//! messages ([`crate::run_child`]).

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::hash::{BuildHasher, RandomState};
use std::io;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rquickjs::context::EvalOptions;
use rquickjs::{Context, Ctx, Function, Object, Persistent, Runtime, Value};

use crate::messages::{FromRun, Json, RunStart, ToRun};

/// The runtime of the playground, bundled for QuickJS.
pub const RUNTIME_SCRIPT: &str = include_str!("../runtime/runtime.js");

/// The name the runtime's frames carry; never `playground.js`, which is the script's.
const RUNTIME_FILE: &str = "datardo-runtime.js";

/// The name the script's frames carry, from which the runtime reads the lines of calls and errors.
const SCRIPT_FILE: &str = "playground.js";

/// How long the run waits for a message before it looks again at Stop and at its time.
const POLL: Duration = Duration::from_millis(50);

/// The longest `sleep` that waits its time; a longer one, or one that is not a number, waits 1 ms, as Node's timers.
const LONGEST_SLEEP_MS: f64 = 2_147_483_647.0;

/// What a run may use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    /// The memory of QuickJS's heap, in bytes; past it, an allocation fails with *out of memory*.
    pub memory: usize,
    /// The stack QuickJS may use, in bytes; past it, a call fails with *stack overflow*.
    pub stack: usize,
    /// How long the run may last; none by default, so that only **Stop** ends a long script.
    pub time: Option<Duration>,
}

impl Default for Limits {
    /// 1 GiB of memory, 1 MiB of stack, and no time limit.
    fn default() -> Self {
        Limits { memory: 1 << 30, stack: 1 << 20, time: None }
    }
}

/// What stops a run from another thread: the run's interrupt handler ends the script at its next instructions.
#[derive(Debug, Clone, Default)]
pub struct Stop(Arc<AtomicBool>);

impl Stop {
    /// A stop not yet asked for.
    pub fn new() -> Self {
        Stop::default()
    }

    /// Asks the run to stop.
    pub fn stop(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    /// Whether the run was asked to stop.
    pub fn is_stopped(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// What a [`Channel`] gives the run when it waits.
#[derive(Debug, Clone, PartialEq)]
pub enum Incoming {
    /// A message of the core.
    Message(ToRun),
    /// Nothing came in the time given.
    Timeout,
    /// The core is gone: nothing more will come.
    Closed,
}

/// The way between a run and the core.
pub trait Channel {
    /// Sends a message of the run to the core. An error means the core is gone.
    fn post(&mut self, message: FromRun) -> io::Result<()>;

    /// The next message of the core, waiting at most `wait`.
    fn next(&mut self, wait: Duration) -> Incoming;
}

/// How a run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ending {
    /// The script ended, and its last message (`done` or `failed`) was sent.
    Finished,
    /// [`Stop`] was asked for.
    Stopped,
    /// The run lasted longer than [`Limits::time`].
    TimeLimit,
    /// The script waits for something that will never come (no call answered, no `sleep`, nothing to run).
    Stalled,
    /// The core is gone.
    Closed,
    /// The runtime itself failed, with what it said: a fault of Datardo, not of the script.
    Broken(String),
}

/// A `sleep` of the script, waiting for its time.
struct Timer {
    due: Instant,
    callback: Persistent<Function<'static>>,
}

/// What the functions given to the runtime share with the run.
#[derive(Default)]
struct Host {
    /// The messages the runtime posted, as JSON text, not yet sent.
    outbox: Vec<String>,
    timers: Vec<Timer>,
}

type SharedHost = Rc<RefCell<Host>>;

/// Runs a script from its message `start` until it ends, sending its calls through `channel` and taking the answers.
pub fn run_script(start: &RunStart, channel: &mut dyn Channel, limits: &Limits, stop: &Stop) -> Ending {
    let runtime = match Runtime::new() {
        Ok(runtime) => runtime,
        Err(error) => return Ending::Broken(error.to_string()),
    };
    runtime.set_memory_limit(limits.memory);
    runtime.set_max_stack_size(limits.stack);
    let deadline = limits.time.and_then(|time| Instant::now().checked_add(time));
    let interrupt = stop.clone();
    runtime.set_interrupt_handler(Some(Box::new(move || {
        interrupt.is_stopped() || deadline.is_some_and(|deadline| Instant::now() >= deadline)
    })));
    let context = match Context::full(&runtime) {
        Ok(context) => context,
        Err(error) => return Ending::Broken(error.to_string()),
    };
    let mut run = ScriptRun {
        runtime: &runtime,
        context: &context,
        host: SharedHost::default(),
        receive: None,
        outstanding: BTreeSet::new(),
        stop,
        deadline,
    };
    let ending = run.run(start, channel);
    run.release();
    ending
}

/// The statements of a script (`playground.statements`), as the runtime's parser finds them: a list of
/// `{ firstLine, lastLine, start, end }`, the offsets in UTF-16 code units, empty for a script that does not parse.
/// The runtime is loaded into a fresh context, as for a run, and nothing of the script runs.
///
/// # Errors
/// What the runtime said when it failed: a fault of Datardo, not of the script.
pub fn script_statements(text: &str, limits: &Limits) -> Result<Json, String> {
    let runtime = Runtime::new().map_err(|error| error.to_string())?;
    runtime.set_memory_limit(limits.memory);
    runtime.set_max_stack_size(limits.stack);
    let context = Context::full(&runtime).map_err(|error| error.to_string())?;
    let host = SharedHost::default();
    let found = context.with(|ctx| -> Result<String, String> {
        install_host(&ctx, &host).map_err(|error| failure(&ctx, error))?;
        ctx.eval_with_options::<(), _>(RUNTIME_SCRIPT, global_code(RUNTIME_FILE))
            .map_err(|error| failure(&ctx, error))?;
        let runtime: Object = ctx.globals().get("__datardoRuntime").map_err(|error| failure(&ctx, error))?;
        let statements: Function = runtime.get("statements").map_err(|error| failure(&ctx, error))?;
        statements.call((text.to_owned(),)).map_err(|error| failure(&ctx, error))
    })?;
    serde_json::from_str(&found).map_err(|error| error.to_string())
}

/// One run: the engine, and what the run keeps of the script between its turns.
struct ScriptRun<'a> {
    runtime: &'a Runtime,
    context: &'a Context,
    host: SharedHost,
    /// The runtime's function that takes the core's answers.
    receive: Option<Persistent<Function<'static>>>,
    /// The calls sent and not yet answered.
    outstanding: BTreeSet<u64>,
    stop: &'a Stop,
    deadline: Option<Instant>,
}

impl ScriptRun<'_> {
    fn run(&mut self, start: &RunStart, channel: &mut dyn Channel) -> Ending {
        if let Err(problem) = self.begin(start) {
            return self.interrupted().unwrap_or(Ending::Broken(problem));
        }
        loop {
            if let Some(ending) = self.interrupted() {
                return ending;
            }
            if let Some(ending) = self.flush(channel) {
                return ending;
            }
            if self.runtime.is_job_pending() {
                // A job that throws is a promise of the script that failed: its error reaches whoever awaits it.
                let _ = self.runtime.execute_pending_job();
                continue;
            }
            match self.fire_timers() {
                Ok(true) => continue,
                Ok(false) => {}
                Err(problem) => return self.interrupted().unwrap_or(Ending::Broken(problem)),
            }
            let next_timer =
                self.host.try_borrow().ok().and_then(|host| host.timers.iter().map(|timer| timer.due).min());
            if next_timer.is_none() && self.outstanding.is_empty() {
                return Ending::Stalled;
            }
            let wait = next_timer.map_or(POLL, |due| due.saturating_duration_since(Instant::now()).min(POLL));
            match channel.next(wait) {
                Incoming::Message(message) => {
                    if let Err(problem) = self.deliver(&message) {
                        return self.interrupted().unwrap_or(Ending::Broken(problem));
                    }
                }
                Incoming::Timeout => {}
                Incoming::Closed => return Ending::Closed,
            }
        }
    }

    /// Whether the run must end now: stopped, or out of time.
    fn interrupted(&self) -> Option<Ending> {
        if self.stop.is_stopped() {
            Some(Ending::Stopped)
        } else if self.deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            Some(Ending::TimeLimit)
        } else {
            None
        }
    }

    /// Gives the runtime its host, loads it, and starts the script.
    fn begin(&mut self, start: &RunStart) -> Result<(), String> {
        let message = serde_json::to_string(&ToRun::Start(start.clone())).map_err(|error| error.to_string())?;
        let host = self.host.clone();
        let receive = self.context.with(|ctx| -> Result<Persistent<Function<'static>>, String> {
            install_host(&ctx, &host).map_err(|error| failure(&ctx, error))?;
            ctx.eval_with_options::<(), _>(RUNTIME_SCRIPT, global_code(RUNTIME_FILE))
                .map_err(|error| failure(&ctx, error))?;
            let runtime: Object = ctx.globals().get("__datardoRuntime").map_err(|error| failure(&ctx, error))?;
            let start: Function = runtime.get("start").map_err(|error| failure(&ctx, error))?;
            let receive: Function = start.call((message,)).map_err(|error| failure(&ctx, error))?;
            Ok(Persistent::save(&ctx, receive))
        })?;
        self.receive = Some(receive);
        Ok(())
    }

    /// Sends what the runtime posted; the run is over once its last message is sent.
    fn flush(&mut self, channel: &mut dyn Channel) -> Option<Ending> {
        let posted = match self.host.try_borrow_mut() {
            Ok(mut host) => std::mem::take(&mut host.outbox),
            Err(_) => return Some(Ending::Broken("The host of the run is in use".into())),
        };
        for text in posted {
            let message = match serde_json::from_str::<FromRun>(&text) {
                Ok(message) => message,
                Err(error) => return Some(Ending::Broken(format!("The runtime posted {text}: {error}"))),
            };
            if let FromRun::Call { id, .. } = &message {
                self.outstanding.insert(*id);
            }
            let last = message.is_last();
            if channel.post(message).is_err() {
                return Some(Ending::Closed);
            }
            if last {
                return Some(Ending::Finished);
            }
        }
        None
    }

    /// Gives the runtime an answer of the core.
    fn deliver(&mut self, message: &ToRun) -> Result<(), String> {
        let id = match message {
            ToRun::Start(_) | ToRun::Statements { .. } => return Ok(()),
            ToRun::Reply { id, .. } | ToRun::Throw { id, .. } => *id,
        };
        if !self.outstanding.remove(&id) {
            return Ok(());
        }
        let Some(receive) = self.receive.clone() else {
            return Err("The run has not started".into());
        };
        let text = serde_json::to_string(message).map_err(|error| error.to_string())?;
        self.context.with(|ctx| {
            let receive = receive.restore(&ctx).map_err(|error| failure(&ctx, error))?;
            receive.call::<_, ()>((text,)).map_err(|error| failure(&ctx, error))
        })
    }

    /// Calls back the `sleep`s whose time has come; whether there was one.
    fn fire_timers(&mut self) -> Result<bool, String> {
        let now = Instant::now();
        let due: Vec<Timer> = match self.host.try_borrow_mut() {
            Ok(mut host) => {
                let (due, waiting) = std::mem::take(&mut host.timers).into_iter().partition(|timer| timer.due <= now);
                host.timers = waiting;
                due
            }
            Err(_) => return Err("The host of the run is in use".into()),
        };
        let fired = !due.is_empty();
        let mut due = due;
        due.sort_by_key(|timer| timer.due);
        self.context.with(|ctx| {
            for timer in due {
                let callback = timer.callback.restore(&ctx).map_err(|error| failure(&ctx, error))?;
                callback.call::<_, ()>(()).map_err(|error| failure(&ctx, error))?;
            }
            Ok::<_, String>(())
        })?;
        Ok(fired)
    }

    /// Lets go of what the run keeps of the script, before its context and runtime are dropped.
    fn release(&mut self) {
        let receive = self.receive.take();
        let timers = self.host.try_borrow_mut().map(|mut host| std::mem::take(&mut host.timers)).unwrap_or_default();
        self.context.with(|_ctx| {
            drop(receive);
            drop(timers);
        });
    }
}

/// Options to run text as global code, not strict, its frames named `filename`.
fn global_code(filename: &str) -> EvalOptions {
    let mut options = EvalOptions::default();
    options.global = true;
    options.strict = false;
    options.filename = Some(filename.to_string());
    options
}

/// Defines `__datardoHost`, which the runtime takes off the global object as it loads.
fn install_host<'js>(ctx: &Ctx<'js>, host: &SharedHost) -> rquickjs::Result<()> {
    let object = Object::new(ctx.clone())?;

    let outbox = host.clone();
    let post = Function::new(ctx.clone(), move |ctx: Ctx<'js>, message: String| -> rquickjs::Result<()> {
        outbox.try_borrow_mut().map_err(|_| busy(&ctx))?.outbox.push(message);
        Ok(())
    })?;
    object.set("post", post)?;

    let evaluate = Function::new(ctx.clone(), |ctx: Ctx<'js>, code: String| -> rquickjs::Result<Value<'js>> {
        ctx.eval_with_options(code, global_code(SCRIPT_FILE))
    })?;
    object.set("evaluate", evaluate)?;

    let random = Function::new(ctx.clone(), |size: u32| random_bytes(size));
    object.set("random", random?)?;

    let timers = host.clone();
    let sleep = Function::new(
        ctx.clone(),
        move |ctx: Ctx<'js>, milliseconds: f64, callback: Function<'js>| -> rquickjs::Result<()> {
            let milliseconds =
                if milliseconds.is_finite() && milliseconds <= LONGEST_SLEEP_MS { milliseconds.max(0.0) } else { 1.0 };
            let now = Instant::now();
            let due = now.checked_add(Duration::from_secs_f64(milliseconds / 1000.0)).unwrap_or(now);
            let callback = Persistent::save(&ctx, callback);
            timers.try_borrow_mut().map_err(|_| busy(&ctx))?.timers.push(Timer { due, callback });
            Ok(())
        },
    )?;
    object.set("sleep", sleep)?;

    ctx.globals().set("__datardoHost", object)
}

/// The error a function of the host throws when the run holds its state, which it never does while the script runs.
fn busy(ctx: &Ctx<'_>) -> rquickjs::Error {
    rquickjs::Exception::throw_internal(ctx, "The host of the run is in use")
}

/// Random bytes from the system: each word hashed with keys the system's random source gave.
fn random_bytes(size: u32) -> Vec<u8> {
    let size = usize::try_from(size.min(4096)).unwrap_or(0);
    let mut bytes = Vec::with_capacity(size + 8);
    let mut word = 0_u64;
    while bytes.len() < size {
        bytes.extend_from_slice(&RandomState::new().hash_one(word).to_le_bytes());
        word += 1;
    }
    bytes.truncate(size);
    bytes
}

/// What an error of the engine says, with the message and the stack of the exception it threw.
fn failure(ctx: &Ctx<'_>, error: rquickjs::Error) -> String {
    if !matches!(error, rquickjs::Error::Exception) {
        return error.to_string();
    }
    let thrown = ctx.catch();
    if let Some(exception) = thrown.as_exception() {
        return exception.to_string();
    }
    thrown
        .as_string()
        .and_then(|text| text.to_string().ok())
        .unwrap_or_else(|| format!("An exception of type {}", thrown.type_name()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_random_bytes_of_the_size_asked_that_differ() {
        let first = random_bytes(16);
        let second = random_bytes(16);
        assert_eq!(first.len(), 16);
        assert_eq!(random_bytes(5).len(), 5);
        assert_ne!(first, second);
    }

    #[test]
    fn names_the_frames_of_the_runtime_apart_from_the_script() {
        assert!(!RUNTIME_FILE.contains(SCRIPT_FILE));
        assert!(RUNTIME_SCRIPT.contains("__datardoRuntime"));
    }
}
