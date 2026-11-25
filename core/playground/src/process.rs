//! The process of a run as the core starts it (`playground.run`, `playground.stop`, T6, D78): the Datardo binary again,
//! with [`PLAYGROUND_ARGUMENT`], none of the user's environment but what Windows needs to start a process, and its error
//! output thrown away. The core writes it the message `start`, reads its calls, prints and last message, answers the
//! calls, and kills it on **Stop** or once the run has ended.

use std::ffi::OsStr;
use std::io;
use std::process::{ExitStatus, Stdio};

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

use crate::child::PLAYGROUND_ARGUMENT;
use crate::messages::{FromRun, Json, RunStart, ToRun};

/// The variables of the environment the process keeps: none of the user's, but those Windows needs to start it.
const KEPT_VARIABLES: [&str; 5] = ["SystemRoot", "SYSTEMROOT", "windir", "TEMP", "TMP"];

/// Windows' `CREATE_NO_WINDOW`: the process opens no console.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// The process of one run, from the core's side.
#[derive(Debug)]
pub struct PlaygroundProcess {
    child: Child,
    input: Option<ChildStdin>,
    output: Lines<BufReader<ChildStdout>>,
}

impl PlaygroundProcess {
    /// Starts `program` (the Datardo binary, `std::env::current_exe()`) as the process of a run, and sends it `start`.
    pub async fn start(program: impl AsRef<OsStr>, start: RunStart) -> io::Result<Self> {
        let mut process = Self::spawn(program)?;
        process.send(&ToRun::Start(start)).await?;
        Ok(process)
    }

    /// The statements of a script (`playground.statements`, for **Run statement**): `program` started as the process
    /// of a run is sent `statements` in place of `start`, answers them and ends. A list of `{ firstLine, lastLine,
    /// start, end }`, empty for a script that does not parse.
    pub async fn statements(program: impl AsRef<OsStr>, text: &str) -> io::Result<Json> {
        let mut process = Self::spawn(program)?;
        process.send(&ToRun::Statements { text: text.to_owned() }).await?;
        let answer = process.next().await;
        process.stop().await?;
        match answer? {
            Some(FromRun::Statements { statements }) => Ok(statements),
            Some(_) => Err(io::Error::new(io::ErrorKind::InvalidData, "The process did not answer the statements")),
            None => Err(io::Error::new(io::ErrorKind::UnexpectedEof, "The process ended before the statements")),
        }
    }

    /// Starts `program` as the process of a run, which waits for its first message.
    fn spawn(program: impl AsRef<OsStr>) -> io::Result<Self> {
        let mut command = Command::new(program);
        command
            .arg(PLAYGROUND_ARGUMENT)
            .env_clear()
            .envs(KEPT_VARIABLES.iter().filter_map(|name| std::env::var_os(name).map(|value| (*name, value))))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        #[cfg(windows)]
        command.creation_flags(CREATE_NO_WINDOW);
        let mut child = command.spawn()?;
        let input = child.stdin.take();
        let output = child
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("The process of the run has no output"))
            .map(|stdout| BufReader::new(stdout).lines())?;
        Ok(PlaygroundProcess { child, input, output })
    }

    /// Sends a message to the process: an answer to one of its calls.
    pub async fn send(&mut self, message: &ToRun) -> io::Result<()> {
        let mut line = serde_json::to_vec(message)?;
        line.push(b'\n');
        let input = self.input.as_mut().ok_or_else(|| io::Error::from(io::ErrorKind::BrokenPipe))?;
        input.write_all(&line).await?;
        input.flush().await
    }

    /// The next message of the process; none once it has ended (with its last message, or before it: killed, out of
    /// memory). Safe to cancel, as in `tokio::select!` beside **Stop**.
    pub async fn next(&mut self) -> io::Result<Option<FromRun>> {
        loop {
            let Some(line) = self.output.next_line().await? else {
                return Ok(None);
            };
            if line.trim().is_empty() {
                continue;
            }
            return serde_json::from_str(&line)
                .map(Some)
                .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error));
        }
    }

    /// Ends the process at once, without waiting for the script (**Stop**, or the end of the run), and waits for it
    /// to be gone.
    pub async fn stop(&mut self) -> io::Result<()> {
        self.input = None;
        match self.child.kill().await {
            Ok(()) => Ok(()),
            // Already gone.
            Err(error) if error.kind() == io::ErrorKind::InvalidInput => Ok(()),
            Err(error) => Err(error),
        }
    }

    /// Waits for the process to end, and gives how it ended.
    pub async fn wait(&mut self) -> io::Result<ExitStatus> {
        self.child.wait().await
    }

    /// The system's id of the process, while it runs.
    pub fn id(&self) -> Option<u32> {
        self.child.id()
    }
}
