//! The process of a run as the core starts it (`playground.run`, `playground.stop`): this test binary is started
//! again with `--playground`, as the Datardo binary is, and the core's side answers its calls through the pipes.
//! It has a `main` of its own (`harness = false`) so that it can be that process.

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::process::ExitCode;
use std::time::Duration;

use datardo_playground::{FromRun, PLAYGROUND_ARGUMENT, PlaygroundProcess, RunError, RunStart, ToRun, exit, run_child};
use serde_json::json;

type Outcome = Result<(), String>;
type Test = fn() -> Pin<Box<dyn Future<Output = Outcome>>>;

fn main() -> ExitCode {
    if std::env::args().nth(1).as_deref() == Some(PLAYGROUND_ARGUMENT) {
        return run_child();
    }
    let tests: [(&str, Test); 5] = [
        ("answers_the_statements_of_a_script_and_ends", || Box::pin(answers_the_statements())),
        ("runs_a_script_in_a_process_of_its_own_and_answers_its_calls", || Box::pin(answers_its_calls())),
        ("reports_the_error_of_the_script_and_its_line", || Box::pin(reports_the_error())),
        ("ends_the_process_of_an_endless_loop_on_stop", || Box::pin(ends_on_stop())),
        ("ends_a_process_whose_script_waits_for_what_never_comes", || Box::pin(ends_when_stalled())),
    ];
    let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(runtime) => runtime,
        Err(error) => {
            eprintln!("no runtime: {error}");
            return ExitCode::FAILURE;
        }
    };
    let filter = std::env::args().skip(1).find(|argument| !argument.starts_with('-'));
    let mut failed = 0;
    for (name, test) in tests {
        if filter.as_deref().is_some_and(|filter| !name.contains(filter)) {
            continue;
        }
        match runtime.block_on(async { tokio::time::timeout(Duration::from_secs(30), test()).await }) {
            Ok(Ok(())) => println!("test {name} ... ok"),
            Ok(Err(problem)) => {
                failed += 1;
                println!("test {name} ... FAILED: {problem}");
            }
            Err(_) => {
                failed += 1;
                println!("test {name} ... FAILED: timed out");
            }
        }
    }
    if failed == 0 { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

/// This binary, started again as the process of a run.
fn program() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|error| error.to_string())
}

async fn started(source: &str) -> Result<PlaygroundProcess, String> {
    let start = RunStart { text: source.into(), database: "shop".into(), first_line: 1 };
    PlaygroundProcess::start(program()?, start).await.map_err(|error| error.to_string())
}

async fn next(process: &mut PlaygroundProcess) -> Result<Option<FromRun>, String> {
    process.next().await.map_err(|error| error.to_string())
}

fn same<T: PartialEq + std::fmt::Debug>(found: T, expected: T) -> Outcome {
    if found == expected { Ok(()) } else { Err(format!("found {found:?}, expected {expected:?}")) }
}

async fn answers_its_calls() -> Outcome {
    let mut process = started("const n = db.orders.countDocuments();\nprint(\"n\", n);\nn").await?;
    let Some(FromRun::Call { id, call }) = next(&mut process).await? else {
        return Err("expected a call".into());
    };
    same(&call["method"], &json!("countDocuments"))?;
    same(&call["line"], &json!(1))?;
    process.send(&ToRun::Reply { id, value: json!({ "$numberInt": "4" }) }).await.map_err(|error| error.to_string())?;
    same(next(&mut process).await?, Some(FromRun::Print { line: "n 4".into() }))?;
    same(
        next(&mut process).await?,
        Some(FromRun::Done {
            value: json!({ "kind": "value", "value": { "$numberInt": "4" } }),
            database: "shop".into(),
        }),
    )?;
    same(next(&mut process).await?, None)?;
    let status = process.wait().await.map_err(|error| error.to_string())?;
    same(status.code(), Some(i32::from(exit::ENDED)))
}

async fn reports_the_error() -> Outcome {
    let mut process = started("const u = null;\nu.name").await?;
    match next(&mut process).await? {
        Some(FromRun::Failed { error: RunError { message, line }, database }) => {
            same(line, Some(2))?;
            same(database.as_str(), "shop")?;
            if message.starts_with("TypeError: ") { Ok(()) } else { Err(format!("unexpected message {message}")) }
        }
        other => Err(format!("expected failed, got {other:?}")),
    }
}

async fn ends_on_stop() -> Outcome {
    let mut process = started("while (true) {}").await?;
    tokio::select! {
        message = process.next() => return Err(format!("expected nothing, got {message:?}")),
        () = tokio::time::sleep(Duration::from_millis(300)) => {}
    }
    process.stop().await.map_err(|error| error.to_string())?;
    same(next(&mut process).await?, None)?;
    let status = process.wait().await.map_err(|error| error.to_string())?;
    if status.success() { Err("the process ended by itself".into()) } else { Ok(()) }
}

async fn answers_the_statements() -> Outcome {
    let statements = PlaygroundProcess::statements(program()?, "use(\"shop\")\ndb.orders.find()")
        .await
        .map_err(|error| error.to_string())?;
    same(
        statements,
        json!([
            { "firstLine": 1, "lastLine": 1, "start": 0, "end": 11 },
            { "firstLine": 2, "lastLine": 2, "start": 12, "end": 28 },
        ]),
    )
}

async fn ends_when_stalled() -> Outcome {
    let mut process = started("new Promise(() => {})").await?;
    same(next(&mut process).await?, None)?;
    let status = process.wait().await.map_err(|error| error.to_string())?;
    same(status.code(), Some(i32::from(exit::STALLED)))
}
