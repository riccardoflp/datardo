//! Opens the runner's questions and confirmations in the window, through the app's state, and waits for the answer
//! the window sends back through the bridge (`runner.ask`, `runner.confirm`). Ported from `src/main/dialogs.ts`,
//! which the core's application keeps beside the runner.

use crate::ports::{Dialogs, PortFuture, StateHolder};
use datardo_shared::bridge::DialogAnswer;
use datardo_shared::feature::Answers;
use datardo_shared::ids::{FeatureId, QuestionId};
use datardo_shared::question::Question;
use datardo_shared::state::AppEvent;
use datardo_shared::state::runner::{Confirmation, OpenDialog, RunnerEvent};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tokio::sync::oneshot;

/// A dialog waiting for its answer: the feature that opened it, and where the answer goes.
struct Waiting {
    feature: FeatureId,
    answer: oneshot::Sender<Option<Answers>>,
}

/// The dialogs open and what is waited for.
#[derive(Default)]
struct Open {
    next: u64,
    waiting: HashMap<QuestionId, Waiting>,
    order: Vec<QuestionId>,
}

/// The dialogs the window shows for the runner, and the answers it waits for.
pub struct WindowDialogs {
    state: Arc<dyn StateHolder>,
    open: Mutex<Open>,
}

impl WindowDialogs {
    /// Opens dialogs through `state`.
    #[must_use]
    pub fn new(state: Arc<dyn StateHolder>) -> Self {
        Self { state, open: Mutex::new(Open { next: 1, ..Open::default() }) }
    }

    fn open(&self) -> MutexGuard<'_, Open> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The window answered, or cancelled when `answers` is `None`.
    pub fn answer(&self, answer: DialogAnswer) {
        let waiting = {
            let mut open = self.open();
            open.order.retain(|id| id != &answer.id);
            open.waiting.remove(&answer.id)
        };
        let Some(waiting) = waiting else {
            return;
        };
        self.state.dispatch(AppEvent::Runner(RunnerEvent::DialogClosed { id: answer.id }));
        // The feature may have stopped waiting meanwhile: nobody hears the answer then.
        let _ = waiting.answer.send(answer.answers);
    }

    /// Cancels every dialog still open: the window was closed or reloaded.
    pub fn cancel_all(&self) {
        let ids = self.open().order.clone();
        for id in ids {
            self.answer(DialogAnswer { id, answers: None });
        }
    }

    fn opened(
        &self,
        dialog: impl FnOnce(QuestionId) -> OpenDialog,
        feature: &FeatureId,
    ) -> PortFuture<'static, Option<Answers>> {
        let (sender, receiver) = oneshot::channel();
        let id = {
            let mut open = self.open();
            let id = QuestionId::from(format!("dialog-{}", open.next));
            open.next += 1;
            open.waiting.insert(id.clone(), Waiting { feature: feature.clone(), answer: sender });
            open.order.push(id.clone());
            id
        };
        self.state.dispatch(AppEvent::Runner(RunnerEvent::DialogOpened { dialog: dialog(id) }));
        Box::pin(async move { receiver.await.unwrap_or(None) })
    }
}

impl Dialogs for WindowDialogs {
    fn ask(&self, feature: &FeatureId, question: Question) -> PortFuture<'static, Option<Answers>> {
        let opener = feature.clone();
        self.opened(move |id| OpenDialog::Question { id, feature: opener, question }, feature)
    }

    fn confirm(&self, feature: &FeatureId, confirmation: Confirmation) -> PortFuture<'static, bool> {
        let opener = feature.clone();
        let answered = self.opened(move |id| OpenDialog::Confirmation { id, feature: opener, confirmation }, feature);
        Box::pin(async move { answered.await.is_some() })
    }

    /// Cancels the dialogs a feature has open: a run stopped while it waits for the answer to a drop.
    fn dismiss(&self, feature: &FeatureId) {
        let ids: Vec<QuestionId> = {
            let open = self.open();
            open.order
                .iter()
                .filter(|id| open.waiting.get(*id).is_some_and(|waiting| &waiting.feature == feature))
                .cloned()
                .collect()
        };
        for id in ids {
            self.answer(DialogAnswer { id, answers: None });
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::ports::MemoryState;
    use datardo_shared::feature::Danger;
    use datardo_shared::state::initial_state;
    use serde_json::json;

    fn question() -> Question {
        serde_json::from_value(json!({ "title": "Rename", "button": "Rename", "fields": [] })).unwrap()
    }

    fn confirmation() -> Confirmation {
        Confirmation {
            title: "Delete".into(),
            danger: Danger::Confirm { text: "Delete?".into(), button: "Delete".into() },
            touches: None,
            steps: vec![],
            undo_line: "Nothing is kept.".into(),
        }
    }

    fn dialogs() -> (Arc<MemoryState>, WindowDialogs) {
        let state = Arc::new(MemoryState::new(initial_state()));
        (Arc::clone(&state), WindowDialogs::new(state))
    }

    mod window_dialogs {
        use super::*;

        #[tokio::test]
        async fn opens_a_question_in_the_state_and_gives_the_answer_the_window_sends() {
            let (state, dialogs) = dialogs();
            let asked = dialogs.ask(&FeatureId::from("test.rename"), question());
            let open = state.get().runner.dialogs.clone();
            assert_eq!(open.len(), 1);
            assert_eq!(open[0].id(), &QuestionId::from("dialog-1"));
            let mut answers = Answers::new();
            answers.insert("name".into(), json!("orders"));
            dialogs.answer(DialogAnswer { id: QuestionId::from("dialog-1"), answers: Some(answers.clone()) });
            assert_eq!(asked.await, Some(answers));
            assert!(state.get().runner.dialogs.is_empty());
        }

        #[tokio::test]
        async fn confirms_with_an_answer_and_cancels_without_one() {
            let (_state, dialogs) = dialogs();
            let feature = FeatureId::from("test.delete");
            let yes = dialogs.confirm(&feature, confirmation());
            let no = dialogs.confirm(&feature, confirmation());
            dialogs.answer(DialogAnswer { id: QuestionId::from("dialog-1"), answers: Some(Answers::new()) });
            dialogs.answer(DialogAnswer { id: QuestionId::from("dialog-2"), answers: None });
            assert!(yes.await);
            assert!(!no.await);
        }

        #[tokio::test]
        async fn closes_as_cancelled_the_dialogs_of_a_feature_or_every_one() {
            let (state, dialogs) = dialogs();
            let dropped = dialogs.ask(&FeatureId::from("playground.run"), question());
            let other = dialogs.ask(&FeatureId::from("test.rename"), question());
            dialogs.dismiss(&FeatureId::from("playground.run"));
            assert_eq!(dropped.await, None);
            assert_eq!(state.get().runner.dialogs.len(), 1);
            dialogs.cancel_all();
            assert_eq!(other.await, None);
            assert!(state.get().runner.dialogs.is_empty());
        }
    }
}
