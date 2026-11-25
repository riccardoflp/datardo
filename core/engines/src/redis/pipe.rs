//! A connection to Redis that Datardo reads and writes itself: commands written in the order they are given, by one
//! task, and replies read by another and handed to what waits for them, in the same order. A command whose caller gave
//! up still has its reply read, so that the order holds. When the socket closes, what still waits fails, and the drop
//! is said, unless the connection was closed on purpose.

use crate::engine::{DropListener, Drops, lock};
use crate::redis::resp::{ReadReply, RespReader};
use crate::transport::socket::BoxStream;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{mpsc, oneshot};
use tokio::task::AbortHandle;

/// What is done with each reply read: given the commands waiting, in order.
pub(crate) type Dispatch<W> = Box<dyn FnMut(&mut VecDeque<W>, ReadReply) + Send>;

/// What is done with a command still waiting when the socket closes.
pub(crate) type Fail<W> = Box<dyn Fn(W) + Send + Sync>;

struct PipeState<W> {
    closed: bool,
    waiting: VecDeque<W>,
}

struct Shared<W> {
    state: Mutex<PipeState<W>>,
    drops: Drops,
    drop_reason: String,
    fail: Fail<W>,
    tasks: Mutex<Vec<AbortHandle>>,
}

impl<W> Shared<W> {
    /// The socket is closed: what waits fails, the drop is said once, and both tasks end.
    fn shut(&self) {
        let waiting = {
            let mut state = lock(&self.state);
            if state.closed {
                return;
            }
            state.closed = true;
            std::mem::take(&mut state.waiting)
        };
        for each in waiting {
            (self.fail)(each);
        }
        self.drops.fire(&self.drop_reason);
        for task in lock(&self.tasks).drain(..) {
            task.abort();
        }
    }
}

/// A connection read and written by two tasks.
pub(crate) struct Pipe<W: Send + 'static> {
    shared: Arc<Shared<W>>,
    writes: mpsc::UnboundedSender<Vec<u8>>,
}

impl<W: Send + 'static> Pipe<W> {
    /// Starts reading and writing the socket.
    pub(crate) fn start(stream: BoxStream, mut dispatch: Dispatch<W>, fail: Fail<W>, drop_reason: &str) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(PipeState { closed: false, waiting: VecDeque::new() }),
            drops: Drops::default(),
            drop_reason: drop_reason.to_owned(),
            fail,
            tasks: Mutex::new(Vec::new()),
        });
        let (mut read, mut write) = tokio::io::split(stream);
        let (writes, mut to_write) = mpsc::unbounded_channel::<Vec<u8>>();
        let reading = {
            let shared = Arc::clone(&shared);
            tokio::spawn(async move {
                let mut reader = RespReader::new();
                let mut buffer = vec![0_u8; 64 * 1024];
                loop {
                    let count = match read.read(&mut buffer).await {
                        Ok(0) | Err(_) => break,
                        Ok(count) => count,
                    };
                    let Ok(replies) = reader.push(&buffer[..count]) else { break };
                    let mut state = lock(&shared.state);
                    for reply in replies {
                        dispatch(&mut state.waiting, reply);
                    }
                }
                shared.shut();
            })
        };
        let writing = {
            let shared = Arc::clone(&shared);
            tokio::spawn(async move {
                while let Some(bytes) = to_write.recv().await {
                    if write.write_all(&bytes).await.is_err() || write.flush().await.is_err() {
                        break;
                    }
                }
                shared.shut();
            })
        };
        lock(&shared.tasks).extend([reading.abort_handle(), writing.abort_handle()]);
        Self { shared, writes }
    }

    /// Writes a command and what waits for its reply, at once and in order; gives back what waits when the
    /// connection is closed.
    pub(crate) fn enqueue(&self, waiting: W, bytes: Vec<u8>) -> Result<(), W> {
        let mut state = lock(&self.shared.state);
        if state.closed {
            return Err(waiting);
        }
        if self.writes.send(bytes).is_err() {
            return Err(waiting);
        }
        state.waiting.push_back(waiting);
        Ok(())
    }

    /// Whether the connection is closed.
    pub(crate) fn is_closed(&self) -> bool {
        lock(&self.shared.state).closed
    }

    /// Closes the connection on purpose: what waits fails, and no drop is said.
    pub(crate) fn close(&self) {
        self.shared.drops.silence();
        self.shared.shut();
    }

    /// Calls `listener` once when the connection is lost by itself.
    pub(crate) fn on_drop(&self, listener: DropListener) {
        self.shared.drops.listen(listener);
    }
}

impl<W: Send + 'static> Drop for Pipe<W> {
    fn drop(&mut self) {
        self.close();
    }
}

/// What waits for one reply.
pub(crate) type Answer = oneshot::Sender<ReadReply>;

/// Gives the reply to the first command waiting; a command given up drops it.
pub(crate) fn answer_first(waiting: &mut VecDeque<Answer>, read: ReadReply) {
    if let Some(first) = waiting.pop_front() {
        // The caller may have given up: its reply is read and dropped.
        let _ = first.send(read);
    }
}

/// A command still waiting when the socket closes: its caller sees the channel closed.
pub(crate) fn fail_answer() -> Fail<Answer> {
    Box::new(|answer: Answer| drop(answer))
}
