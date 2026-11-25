//! The process of a run, as the Datardo binary is when started with [`PLAYGROUND_ARGUMENT`] (`playground.run`, T6,
//! D78): it reads the core's messages on its standard input and writes its own on its standard output, one line of
//! JSON each, runs the script of the first message, and ends with it. When its input closes (the core is gone, or
//! has stopped the run), the script is stopped at its next instructions. A first message `statements` instead asks
//! for the statements of a script (`playground.statements`): the process answers them and ends, running nothing.

use std::io::{self, BufRead, Write};
use std::process::ExitCode;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use crate::messages::{FromRun, RunStart, ToRun};
use crate::run::{Channel, Ending, Incoming, Limits, Stop, run_script, script_statements};

/// The argument that starts the Datardo binary as the process of a run.
pub const PLAYGROUND_ARGUMENT: &str = "--playground";

/// The stack of the thread that runs the script: room above [`Limits::stack`] for the engine's own frames.
const RUN_THREAD_STACK: usize = 16 << 20;

/// How the process of a run exits.
pub mod exit {
    /// The script ended, and its last message was sent; or the run was stopped, or the core is gone.
    pub const ENDED: u8 = 0;
    /// The runtime failed: a fault of Datardo.
    pub const BROKEN: u8 = 1;
    /// The first message was not `start` or `statements`, or none came.
    pub const NO_START: u8 = 2;
    /// The run lasted longer than its limit.
    pub const TIME_LIMIT: u8 = 3;
    /// The script waits for something that will never come.
    pub const STALLED: u8 = 4;
}

/// Runs the process of a run with the default [`Limits`]; the binary's `main` returns what it gives when its first
/// argument is [`PLAYGROUND_ARGUMENT`], before anything else is set up.
pub fn run_child() -> ExitCode {
    run_child_with(Limits::default())
}

/// Runs the process of a run with `limits`.
pub fn run_child_with(limits: Limits) -> ExitCode {
    let stop = Stop::new();
    let (sender, receiver) = mpsc::channel::<ToRun>();
    let reader_stop = stop.clone();
    let reader = thread::Builder::new().name("playground-input".into()).spawn(move || {
        for line in io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if line.trim().is_empty() {
                continue;
            }
            // The core writes only messages; a line that is not one is left out.
            if let Ok(message) = serde_json::from_str::<ToRun>(&line)
                && sender.send(message).is_err()
            {
                break;
            }
        }
        reader_stop.stop();
    });
    if reader.is_err() {
        return ExitCode::from(exit::BROKEN);
    }
    let worker = thread::Builder::new().name("playground-run".into()).stack_size(RUN_THREAD_STACK).spawn(move || {
        let mut channel = StdioChannel { receiver };
        match first_message(&channel.receiver)? {
            First::Start(start) => Some(run_script(&start, &mut channel, &limits, &stop)),
            First::Statements(text) => Some(match script_statements(&text, &limits) {
                Ok(statements) => match channel.post(FromRun::Statements { statements }) {
                    Ok(()) => Ending::Finished,
                    Err(_) => Ending::Closed,
                },
                Err(problem) => Ending::Broken(problem),
            }),
        }
    });
    let ending = match worker.map(thread::JoinHandle::join) {
        Ok(Ok(ending)) => ending,
        Ok(Err(_)) | Err(_) => return ExitCode::from(exit::BROKEN),
    };
    ExitCode::from(match ending {
        None => exit::NO_START,
        Some(Ending::Finished | Ending::Stopped | Ending::Closed) => exit::ENDED,
        Some(Ending::TimeLimit) => exit::TIME_LIMIT,
        Some(Ending::Stalled) => exit::STALLED,
        Some(Ending::Broken(problem)) => {
            // The core throws the process's error output away; it is kept for whoever runs the binary by hand.
            let _ = writeln!(io::stderr(), "{problem}");
            exit::BROKEN
        }
    })
}

/// What the first message asks for: a run, or the statements of a script.
enum First {
    Start(RunStart),
    Statements(String),
}

/// The message `start` (or `statements`), which must come first.
fn first_message(receiver: &Receiver<ToRun>) -> Option<First> {
    match receiver.recv() {
        Ok(ToRun::Start(start)) => Some(First::Start(start)),
        Ok(ToRun::Statements { text }) => Some(First::Statements(text)),
        Ok(_) | Err(_) => None,
    }
}

/// The standard input and output of the process, as the way to the core.
struct StdioChannel {
    receiver: Receiver<ToRun>,
}

impl Channel for StdioChannel {
    fn post(&mut self, message: FromRun) -> io::Result<()> {
        let mut line = serde_json::to_vec(&message)?;
        line.push(b'\n');
        let mut out = io::stdout().lock();
        out.write_all(&line)?;
        out.flush()
    }

    fn next(&mut self, wait: Duration) -> Incoming {
        match self.receiver.recv_timeout(wait) {
            Ok(message) => Incoming::Message(message),
            Err(RecvTimeoutError::Timeout) => Incoming::Timeout,
            Err(RecvTimeoutError::Disconnected) => Incoming::Closed,
        }
    }
}
