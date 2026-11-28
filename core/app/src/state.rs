//! The app's state in the core: changed only through `reduce` (R3.3), each event sent to the window on
//! `datardo:event`, which reduces it into its mirror of the state, and to the parts of the core that follow it (the
//! pins written to `pins.json`, the theme of the window). Ported from `src/main/app-state.ts`.

use crate::core::Events;
use datardo_runner::ports::StateHolder;
use datardo_shared::json::Json;
use datardo_shared::state::{AppEvent, AppState, reduce_in_place};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// What hears each event once the state is reduced, with the state after it.
pub type Listener = Arc<dyn Fn(&AppEvent, &AppState) + Send + Sync>;

/// The state, the window that mirrors it, and who else listens to its events.
pub struct AppStateHolder {
    state: Mutex<Arc<AppState>>,
    events: Events,
    listeners: Mutex<Vec<Listener>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl AppStateHolder {
    /// Starts from `state`, and sends each event on `events`.
    #[must_use]
    pub fn new(state: AppState, events: Events) -> Arc<Self> {
        Arc::new(Self { state: Mutex::new(Arc::new(state)), events, listeners: Mutex::new(Vec::new()) })
    }

    /// Calls `listener` after every change, from now on.
    pub fn listen(&self, listener: Listener) {
        lock(&self.listeners).push(listener);
    }

    /// The state now, as the JSON the window reads (`bridge.state`).
    #[must_use]
    pub fn json(&self) -> Json {
        serde_json::to_value(&*self.get()).unwrap_or(Json::Null)
    }
}

impl StateHolder for AppStateHolder {
    fn get(&self) -> Arc<AppState> {
        Arc::clone(&lock(&self.state))
    }

    fn send_read(&self, read: &str, result: &Json) {
        self.events.send_read(read, result);
    }

    fn dispatch(&self, event: AppEvent) {
        let now = {
            let mut state = lock(&self.state);
            reduce_in_place(Arc::make_mut(&mut state), &event);
            // Sent while the state is held, so that the window reduces the events in the order the core did.
            if let Ok(json) = serde_json::to_value(&event) {
                self.events.send(json);
            }
            Arc::clone(&state)
        };
        // Cloned first: a listener may dispatch again, or listen.
        let listeners: Vec<Listener> = lock(&self.listeners).clone();
        for listener in listeners {
            listener(&event, &now);
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use datardo_shared::state::initial_state;
    use datardo_shared::state::runner::RunnerEvent;
    use datardo_shared::state::window::{WindowChange, WindowEvent};
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn holder() -> (Arc<AppStateHolder>, tokio::sync::mpsc::UnboundedReceiver<Json>) {
        let (events, received) = Events::channel();
        (AppStateHolder::new(initial_state(), events), received)
    }

    fn maximized() -> AppEvent {
        AppEvent::Window(WindowEvent::Changed {
            window: WindowChange { maximized: Some(true), ..WindowChange::default() },
        })
    }

    mod the_state_holder {
        use super::*;

        #[test]
        fn changes_the_state_only_through_the_reducer_and_sends_each_event_to_the_window() {
            let (state, mut received) = holder();
            state.dispatch(maximized());
            assert!(state.get().window.maximized);
            assert_eq!(
                received.try_recv().unwrap(),
                json!({ "slice": "window", "type": "changed", "window": { "maximized": true } })
            );
            assert_eq!(state.json()["window"]["maximized"], json!(true));
        }

        #[test]
        fn tells_the_listeners_after_the_change_with_the_state_after_it() {
            let (state, _received) = holder();
            let heard = Arc::new(AtomicUsize::new(0));
            let counted = Arc::clone(&heard);
            state.listen(Arc::new(move |_, now| {
                if now.window.maximized {
                    counted.fetch_add(1, Ordering::SeqCst);
                }
            }));
            state.dispatch(maximized());
            assert_eq!(heard.load(Ordering::SeqCst), 1);
        }

        #[test]
        fn lets_a_listener_dispatch_again() {
            let (state, mut received) = holder();
            let again = Arc::downgrade(&state);
            state.listen(Arc::new(move |event, _| {
                if matches!(event, AppEvent::Window(_))
                    && let Some(state) = again.upgrade()
                {
                    state.dispatch(AppEvent::Runner(RunnerEvent::LogCleared));
                }
            }));
            state.dispatch(maximized());
            assert_eq!(received.try_recv().unwrap()["slice"], json!("window"));
            assert_eq!(received.try_recv().unwrap(), json!({ "slice": "runner", "type": "log-cleared" }));
        }
    }
}
