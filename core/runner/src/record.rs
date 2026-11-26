//! Ported from `src/runner/record.ts`
//! Recording a plan in the undo history (`runner.run`, step 3; `undo.record`): before the first step the runner calls
//! `undo.record`, which reads what the plan keeps and may ask whether to go on without undo; after the last step it
//! calls it again with the same answers and what failed, and carries out the plan that saves the operation. A failure
//! to save warns and leaves the write done (R4.5).

use crate::decide::{Decided, Hook};
use crate::log::LogEntry;
use crate::notify::Notice;
use crate::ports::CancellationToken;
use crate::runtime::Runner;
use crate::thrown::Thrown;
use datardo_features::runner::text::CAN_BE_UNDONE;
use datardo_features::undo::note::undo_note;
use datardo_features::undo::plans::record_args::{
    announced, record_args_for, record_args_json, recorded_entry, write_target,
};
use datardo_features::undo::state::history::entry_by_id;
use datardo_features::undo::text::record_text;
use datardo_features::undo::types::{UndoEntry, keeps_of, operation_id, undo_settings};
use datardo_shared::feature::{After, Answers, Context, Failure, Level, Plan, Step, Undo};
use datardo_shared::json::Json;
use datardo_shared::state::connections::saved_connection;
use datardo_shared::state::runner::LogKind;
use serde_json::json;
use std::sync::atomic::{AtomicU32, Ordering};

/// The feature the runner calls around a plan that keeps something.
pub const RECORD_FEATURE: &str = "undo.record";

/// What recording learned before the steps.
#[derive(Clone)]
pub enum Recording {
    /// The plan is not recorded.
    Off,
    /// It is, with the hook of `undo.record` and the answers it decided with.
    On {
        /// The hook.
        hook: Box<Hook>,
        /// The answers.
        answers: Answers,
    },
    /// The question was closed: nothing is written.
    Cancelled,
}

/// What saving the record after the steps gave: the operation added, and what follows it (`undo.limits`).
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Recorded {
    /// The operation added.
    pub entry: Option<UndoEntry>,
    /// What follows it.
    pub after: Vec<After>,
}

/// The count of operations made, which tells apart those made in the same millisecond.
static MADE: AtomicU32 = AtomicU32::new(0);

/// A whole number written in base 36, as JavaScript's `toString(36)` writes it.
pub(crate) fn base36(mut number: u64) -> String {
    const DIGITS: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut digits = Vec::new();
    loop {
        digits.push(char::from(DIGITS[usize::try_from(number % 36).unwrap_or_default()]));
        number /= 36;
        if number == 0 {
            break;
        }
    }
    digits.iter().rev().collect()
}

/// The time in milliseconds, as the whole number an identifier is made of.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub(crate) fn whole_time(now: f64) -> u64 {
    now.max(0.0) as u64
}

/// The next count of a counter that goes round at 36 × 36, written in two digits of base 36.
pub(crate) fn next_count(counter: &AtomicU32) -> String {
    let made = counter.fetch_add(1, Ordering::Relaxed).wrapping_add(1) % 1296;
    format!("{:0>2}", base36(u64::from(made)))
}

/// A new operation's identifier: the time in base 36 and a count, which also names its file.
fn new_operation_id(now: f64) -> String {
    format!("{}-{}", base36(whole_time(now)), next_count(&MADE))
}

/// The line on undo of a plan's confirmation (`undo.note`): its reason when it cannot be undone, and otherwise the
/// note.
///
/// # Errors
/// A `datardo.undo` setting that is not declared.
pub fn undo_line(plan: &Plan, context: &Context) -> Result<String, Failure> {
    let keeps = match &plan.undo {
        Undo::Cannot { cannot } => return Ok(cannot.clone()),
        Undo::Keeps { keeps } => keeps,
    };
    let target = write_target(plan);
    let id = target.as_ref().and_then(|target| target.connection()).or_else(|| context.target.connection());
    let connection = id.and_then(|id| saved_connection(&context.state.connections, id));
    let (Some(connection), Some(keeps)) = (connection, keeps_of(keeps)) else {
        return Ok(CAN_BE_UNDONE.to_owned());
    };
    let settings = undo_settings(&context.state.settings)?;
    Ok(undo_note(connection, &plan.undo, announced(&keeps), &settings).line)
}

/// The question is the only one `undo.record` asks: an answer to it is a yes to going on without undo.
fn without_undo(mut answers: Answers) -> Answers {
    answers.insert("withoutUndo".to_owned(), Json::Bool(true));
    answers
}

impl Runner {
    /// Before the first step: the reads of `undo.record`, its question when what is kept is too large, and whether
    /// the plan is recorded. Closing the question cancels the plan, with nothing written.
    ///
    /// # Errors
    /// A read of `undo.record` that failed, or the feature itself.
    pub async fn record_before(
        &self,
        plan: &Plan,
        context: &Context,
        cancel: &CancellationToken,
    ) -> Result<Recording, Thrown> {
        let args = record_args_for(plan, operation_id(&new_operation_id(self.now())));
        let Some(args) = args.filter(|_| self.ports().features.has(RECORD_FEATURE)) else {
            return Ok(Recording::Off);
        };
        let hook = Hook {
            context: Context {
                target: write_target(plan).unwrap_or_else(|| context.target.clone()),
                state: self.ports().state.get(),
                ..context.clone()
            },
            cancel: cancel.clone(),
            answered: Some(without_undo),
        };
        let mut given = Answers::new();
        given.insert("args".to_owned(), record_args_json(&args));
        match self.decide(&hook, RECORD_FEATURE, given).await? {
            Decided::Plan { plan, answers } => Ok(match plan.undo {
                Undo::Keeps { .. } => Recording::On { hook: Box::new(hook), answers },
                Undo::Cannot { .. } => Recording::Off,
            }),
            Decided::Cancelled | Decided::Refused { .. } => Ok(Recording::Cancelled),
        }
    }

    /// After the steps: the plan that saves the operation, carried out; a failure warns and the write stays done.
    pub async fn record_after(
        &self,
        recording: &Recording,
        failed_ids: Vec<Json>,
        inserted_ids: Vec<Json>,
    ) -> Recorded {
        let Recording::On { hook, answers } = recording else {
            return Recorded::default();
        };
        match self.save_record(hook, answers, failed_ids, inserted_ids).await {
            Ok(recorded) => recorded,
            Err(error) => {
                let text = error.text();
                self.log(vec![LogEntry::new(RECORD_FEATURE, LogKind::Error, format!("failed: {text}"))]);
                self.notify(Notice::new(RECORD_FEATURE, Level::Warning, record_text::not_saved(&text)));
                Recorded::default()
            }
        }
    }

    async fn save_record(
        &self,
        hook: &Hook,
        answers: &Answers,
        failed_ids: Vec<Json>,
        inserted_ids: Vec<Json>,
    ) -> Result<Recorded, Thrown> {
        let hook = Hook {
            context: Context { now: self.now(), state: self.ports().state.get(), ..hook.context.clone() },
            ..hook.clone()
        };
        let mut given = answers.clone();
        given.insert("wrote".to_owned(), json!({ "failedIds": failed_ids, "insertedIds": inserted_ids }));
        let Decided::Plan { plan, .. } = self.decide(&hook, RECORD_FEATURE, given).await? else {
            return Ok(Recorded::default());
        };
        if plan.steps.is_empty() {
            return Ok(Recorded::default());
        }
        let size = self.save_steps(&plan.steps).await?;
        Ok(Recorded { entry: recorded_entry(&plan, size), after: plan.after })
    }

    /// Carries out the app steps of the saving plan, each with its two lines in the Log; gives the size of the file.
    async fn save_steps(&self, steps: &[Step]) -> Result<u64, Thrown> {
        let mut size = 0;
        for step in steps {
            let Step::App(step) = step else {
                return Err(Thrown::message(format!("Datardo has no action named {}.", step.text())));
            };
            let Some(action) = self.ports().app_actions.get(&step.action) else {
                return Err(Thrown::message(format!("Datardo has no action named {}.", step.action)));
            };
            self.log(vec![LogEntry::new(RECORD_FEATURE, LogKind::Step, step.text.clone())]);
            let reply = action(step.args.clone(), CancellationToken::new(), None).await?;
            if let Some(number) = reply.as_f64() {
                size = whole_time(number);
            }
            self.log(vec![LogEntry::new(RECORD_FEATURE, LogKind::Outcome, "done")]);
        }
        Ok(size)
    }

    /// Whether the operation recorded is still in the history once the limits ran: one too large is dropped at once.
    #[must_use]
    pub fn is_still_kept(&self, entry: Option<&UndoEntry>) -> bool {
        entry.is_some_and(|entry| entry_by_id(&self.ports().state.get().undo, &entry.id).is_some())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::testing::json_of;
    use crate::testing::world::{WorldOptions, delete_documents, update_documents, world};
    use datardo_shared::bridge::IntentResult;

    fn paid() -> Plan {
        update_documents(&["o1", "o2", "o3"], json!({ "status": "paid" }))
    }

    mod undo_record {
        use super::*;

        #[tokio::test]
        async fn records_a_plan_that_updates_three_documents_before_it_runs_its_file_then_its_entry_with_its_size() {
            let tested = world(WorldOptions::default());
            assert_eq!(tested.start(&paid()).await, IntentResult::Done);
            let entry = json_of(&tested.newest());
            for (field, value) in [
                ("title", json!("Update 3 documents")),
                ("engine", json!("mongodb")),
                ("database", json!("shop")),
                ("collection", json!("orders")),
                ("inserted", json!(0)),
                ("updated", json!(3)),
                ("deleted", json!(0)),
                ("size", json!(2048)),
            ] {
                assert_eq!(entry[field], value, "{field}");
            }
            let written = tested.seen.lock().unwrap().written.clone();
            let befores: Vec<Json> =
                written[0]["records"]["docs"].as_array().unwrap().iter().map(|doc| doc["before"].clone()).collect();
            assert_eq!(
                befores,
                vec![
                    json!({ "_id": "o1", "status": "new", "n": { "$numberInt": "1" } }),
                    json!({ "_id": "o2", "status": "new", "n": { "$numberInt": "2" } }),
                    json!({ "_id": "o3", "status": "new", "n": { "$numberInt": "3" } }),
                ]
            );
            assert_eq!(written[0]["operation"], entry["id"]);
        }

        #[tokio::test]
        async fn asks_before_a_write_by_filter_found_too_large_to_keep_answered_it_runs_without_undo_closed_it_writes_nothing()
         {
            let settings = json!({ "datardo.undo.maxDocumentsPerOperation": 2 });
            let by_status = delete_documents(json!({ "status": "new" }));
            let answered = world(WorldOptions { settings: settings.clone(), ..WorldOptions::default() });
            assert_eq!(answered.start(&by_status).await, IntentResult::Done);
            let questions = json_of(&*answered.test.questions.lock().unwrap());
            assert_eq!(questions.as_array().unwrap().len(), 1);
            assert_eq!(questions[0]["title"], "Continue without the possibility to undo?");
            assert_eq!(questions[0]["button"], "Continue without undo");
            assert_eq!(questions[0]["fields"], json!([]));
            assert!(answered.test.state().undo.entries.is_empty());
            assert!(answered.orders().is_empty());
            let closed = world(WorldOptions { settings, answers: None, ..WorldOptions::default() });
            assert_eq!(closed.start(&by_status).await, IntentResult::Cancelled);
            assert_eq!(closed.orders().len(), 3);
        }

        #[tokio::test]
        async fn says_in_the_confirmation_of_a_write_announced_too_large_that_it_is_not_recorded_and_asks_nothing() {
            let tested = world(WorldOptions {
                settings: json!({ "datardo.undo.maxDocumentsPerOperation": 2 }),
                ..WorldOptions::default()
            });
            assert_eq!(tested.start(&paid()).await, IntentResult::Done);
            assert!(tested.test.questions.lock().unwrap().is_empty());
            assert!(tested.test.state().undo.entries.is_empty());
            assert_eq!(
                tested.test.confirmations.lock().unwrap()[0].undo_line,
                "This can't be undone: the undo history keeps operations of up to 2 documents."
            );
        }

        #[tokio::test]
        async fn warns_when_the_operation_cannot_be_saved_and_the_write_stays_done() {
            let tested =
                world(WorldOptions { add_fails: Some("EACCES: permission denied"), ..WorldOptions::default() });
            assert_eq!(tested.start(&paid()).await, IntentResult::Done);
            assert_eq!(tested.orders()[1]["status"], "paid");
            let texts: Vec<String> =
                tested.test.state().runner.notifications.iter().map(|each| each.text.clone()).collect();
            assert!(texts.contains(
                &"The change was made, but couldn't be saved in the undo history: EACCES: permission denied".to_owned()
            ));
        }
    }

    mod undo_note {
        use super::*;

        #[tokio::test]
        async fn says_in_the_confirmation_that_the_write_can_be_undone() {
            let tested = world(WorldOptions::default());
            tested.start(&paid()).await;
            assert_eq!(
                tested.test.confirmations.lock().unwrap()[0].undo_line,
                "It can be undone from the Undo history."
            );
        }
    }

    mod undo_notification {
        use super::*;

        #[tokio::test]
        async fn puts_undo_first_in_the_notification_of_a_recorded_write() {
            let tested = world(WorldOptions::default());
            tested.start(&paid()).await;
            let entry = tested.newest();
            let last = json_of(tested.test.state().runner.notifications.last().unwrap());
            assert_eq!(last["text"], "Update 3 documents.");
            assert_eq!(last["actions"][0]["label"], "Undo");
            assert_eq!(last["actions"][0]["element"], "undo.revert@notification");
            assert_eq!(last["actions"][0]["feature"], "undo.revert");
            assert_eq!(last["actions"][0]["args"], json!({ "operation": entry.id }));
            assert_eq!(last["element"], "undo.notification@notification");
        }
    }

    #[test]
    fn writes_numbers_in_base_36_as_javascript_does() {
        assert_eq!(base36(0), "0");
        assert_eq!(base36(35), "z");
        assert_eq!(base36(36), "10");
        assert_eq!(base36(1_700_000_000_000), "loyw3v28");
    }

    #[test]
    fn makes_operation_ids_of_the_time_and_a_count_of_two_digits() {
        let id = new_operation_id(1_700_000_000_000.0);
        let (time, count) = id.split_once('-').unwrap_or_default();
        assert_eq!(time, "loyw3v28");
        assert_eq!(count.len(), 2);
    }
}
