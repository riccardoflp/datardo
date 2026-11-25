//! The process of a playground's run (`playground.run`, `playground.runtime`, `playground.stop`; D78, Q150).
//!
//! The code of a playground runs in QuickJS, in a process of its own: the Datardo binary started again with
//! [`PLAYGROUND_ARGUMENT`], given nothing but messages, and ended by **Stop**. Inside it, [`run_child`] loads the runtime
//! of the playground (the TypeScript of `src/main/playground`, bundled into `runtime/runtime.js`) into a fresh context
//! and runs the script there; each call of the script to the database is a message to the core, which runs it through
//! the engine and answers it. On the core's side, [`PlaygroundProcess`] starts that process and carries its messages
//! ([`ToRun`], [`FromRun`]), one line of JSON each.
//!
//! The core parses no JavaScript, so the process does: the message `start` carries the text as written, which the
//! runtime rewrites first (`playground.rewrite`; a text that does not parse ends the run with `failed`, its syntax
//! error on the line of the script); and a process started with `statements` in place of `start` answers the
//! statements of a script (`playground.statements`, for **Run statement**) and ends ([`PlaygroundProcess::statements`]).
//! Apart from these two, the messages have the shapes of the TypeScript (`src/features/playground/runtime/calls.ts`).
//!
//! [`run_script`] runs a script in the calling thread, with any [`Channel`]: the process uses it on its standard input
//! and output, the tests with a database of their own.

mod child;
mod messages;
mod process;
mod run;

pub use child::{PLAYGROUND_ARGUMENT, exit, run_child, run_child_with};
pub use messages::{FromRun, Json, RunError, RunStart, ToRun};
pub use process::PlaygroundProcess;
pub use run::{Channel, Ending, Incoming, Limits, RUNTIME_SCRIPT, Stop, run_script, script_statements};
