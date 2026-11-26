//! Plans on the same connection run one after the other, in the order they were confirmed (`runner.run`). Ported
//! from `src/runner/queue.ts`.

use std::collections::{BTreeSet, HashMap};
use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tokio::sync::watch;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The end of one queued task: its number, and what says it ended (a dropped sender says it as well).
#[derive(Clone)]
struct Tail {
    task: u64,
    ended: watch::Receiver<()>,
}

/// One line of waiting plans for each key.
#[derive(Default)]
pub struct ConnectionQueue {
    tails: Arc<Mutex<HashMap<String, Tail>>>,
    next: Mutex<u64>,
}

/// Takes a task's keys out of the queue once it ended, those whose last task it still is.
struct Leave {
    tails: Arc<Mutex<HashMap<String, Tail>>>,
    keys: Vec<String>,
    task: u64,
    // Dropped with this, which wakes the tasks waiting behind it.
    _ended: watch::Sender<()>,
}

impl Drop for Leave {
    fn drop(&mut self) {
        let mut tails = lock(&self.tails);
        for key in &self.keys {
            if tails.get(key).is_some_and(|tail| tail.task == self.task) {
                tails.remove(key);
            }
        }
    }
}

impl ConnectionQueue {
    /// An empty queue.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Runs `task` once every task before it on the same keys has ended, whatever their outcome. It takes its place
    /// in the lines when the returned future is first polled.
    pub async fn run<T, F>(&self, keys: &[String], task: F) -> T
    where
        F: Future<Output = T>,
    {
        let unique: Vec<String> = keys.iter().cloned().collect::<BTreeSet<_>>().into_iter().collect();
        let (sender, receiver) = watch::channel(());
        let number = {
            let mut next = lock(&self.next);
            *next += 1;
            *next
        };
        let before: Vec<watch::Receiver<()>> = {
            let mut tails = lock(&self.tails);
            let before = unique.iter().filter_map(|key| tails.get(key).map(|tail| tail.ended.clone())).collect();
            for key in &unique {
                tails.insert(key.clone(), Tail { task: number, ended: receiver.clone() });
            }
            before
        };
        let _leave = Leave { tails: Arc::clone(&self.tails), keys: unique, task: number, _ended: sender };
        for mut ended in before {
            // The sender is dropped when the task before ends: `changed` then returns, with an error.
            let _ = ended.changed().await;
        }
        task.await
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::testing::settle;
    use tokio::sync::Notify;

    mod connection_queue {
        use super::*;

        #[tokio::test]
        async fn runs_a_task_behind_every_task_before_it_on_one_of_its_keys_and_others_at_once() {
            let queue = Arc::new(ConnectionQueue::new());
            let order = Arc::new(Mutex::new(Vec::new()));
            let release = Arc::new(Notify::new());
            let task = |name: &'static str, keys: &'static [&'static str], wait: bool| {
                let (queue, order, release) = (Arc::clone(&queue), Arc::clone(&order), Arc::clone(&release));
                tokio::spawn(async move {
                    let keys: Vec<String> = keys.iter().map(|key| (*key).to_owned()).collect();
                    queue
                        .run(&keys, async {
                            lock(&order).push(name);
                            if wait {
                                release.notified().await;
                            }
                        })
                        .await;
                })
            };
            let first = task("x", &["x"], true);
            settle().await;
            let both = task("x and y", &["x", "y"], false);
            settle().await;
            let other = task("y", &["y"], false);
            let alone = task("z", &["z"], false);
            settle().await;
            assert_eq!(*lock(&order), vec!["x", "z"]);
            release.notify_one();
            for each in [first, both, other, alone] {
                each.await.unwrap();
            }
            assert_eq!(*lock(&order), vec!["x", "z", "x and y", "y"]);
        }
    }
}
