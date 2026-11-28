//! Carries out a feature the runner calls by itself around a plan (`undo.record`, `oplog.publish`): calls it again and
//! again with what it learned, sends its reads and asks its questions, until it returns a plan, which is given back to
//! the caller to run as it must, or refuses. Ported from `src/runner/decide.ts`.

use crate::ports::CancellationToken;
use crate::runtime::Runner;
use crate::thrown::Thrown;
use datardo_features::runner::text::NEEDS_A_PERSON;
use datardo_shared::feature::{
    Answers, Context, ContinuingRead, Outcome, Plan, ReadNeed, ReadStart, RunnableFeature, StartedBy,
};
use datardo_shared::ids::{FeatureId, RefusalCode};
use datardo_shared::json::Json;

/// How many times a hook may ask or read before the runner stops it.
const MOST_ROUNDS: usize = 50;

/// What a hook ended with: its plan and the answers that made it, a question closed, or a refusal.
#[derive(Clone, PartialEq, Debug)]
pub enum Decided {
    /// The plan, to run as the caller must.
    Plan {
        /// The plan.
        plan: Box<Plan>,
        /// The answers that made it.
        answers: Answers,
    },
    /// A question was closed.
    Cancelled,
    /// The feature refused.
    Refused {
        /// The code.
        code: RefusalCode,
        /// The message.
        message: String,
    },
}

/// A hook being decided: its context, what cancels its reads, and what an answered question adds.
#[derive(Clone)]
pub struct Hook {
    /// The context the feature is called with (its `feature` is set to the hook's).
    pub context: Context,
    /// What cancels its reads.
    pub cancel: CancellationToken,
    /// What the answers of a question become before the feature is called again.
    pub answered: Option<fn(Answers) -> Answers>,
}

/// What one call of the feature gave.
enum Followed {
    Learned(Answers),
    Ended(Decided),
}

/// The answers so far, with what was learned on top.
pub(crate) fn merged(mut answers: Answers, learned: Answers) -> Answers {
    for (key, value) in learned {
        answers.insert(key, value);
    }
    answers
}

impl Runner {
    /// Calls the hook's feature until it returns a plan or a refusal; a question closed ends it.
    ///
    /// # Errors
    /// No operation of that name, a feature that failed, a read that failed, more than 50 rounds.
    pub async fn decide(&self, hook: &Hook, feature: &str, given: Answers) -> Result<Decided, Thrown> {
        let Some(RunnableFeature::Operation(found)) = self.ports().features.get(feature) else {
            return Err(Thrown::message(format!("Datardo has no operation named {feature}.")));
        };
        let context = Context { feature: FeatureId::from(feature), ..hook.context.clone() };
        let mut answers = given;
        for _ in 0..MOST_ROUNDS {
            let outcome = (found.plan)(&context, &answers)?;
            match self.follow_hook(hook, &context, outcome).await? {
                Followed::Learned(learned) => answers = merged(answers, learned),
                Followed::Ended(Decided::Plan { plan, .. }) => return Ok(Decided::Plan { plan, answers }),
                Followed::Ended(ended) => return Ok(ended),
            }
        }
        Err(Thrown::message(format!("{feature} asked more than {MOST_ROUNDS} times.")))
    }

    async fn follow_hook(&self, hook: &Hook, context: &Context, outcome: Outcome) -> Result<Followed, Thrown> {
        match outcome {
            Outcome::Run { plan } => Ok(Followed::Ended(Decided::Plan { plan, answers: Answers::new() })),
            Outcome::Refuse { code, message } => Ok(Followed::Ended(Decided::Refused { code, message })),
            Outcome::Read { need } => {
                let value = self.read_for(hook, context, &need).await?;
                let mut learned = Answers::new();
                learned.insert(need.key, value);
                Ok(Followed::Learned(learned))
            }
            Outcome::Ask { question } => {
                if context.started_by == StartedBy::Mcp {
                    return Ok(Followed::Ended(Decided::Refused {
                        code: RefusalCode::from("runner.ask/needs-a-person"),
                        message: NEEDS_A_PERSON.to_owned(),
                    }));
                }
                Ok(match self.ports().dialogs.ask(&context.feature, question).await {
                    None => Followed::Ended(Decided::Cancelled),
                    Some(answers) => {
                        Followed::Learned(hook.answered.map_or(answers.clone(), |answered| answered(answers)))
                    }
                })
            }
        }
    }

    async fn read_for(&self, hook: &Hook, context: &Context, need: &ReadNeed) -> Result<Json, Thrown> {
        // A feature that needs a continuing read gets one call of it: what that call's Read gives.
        let (Some(RunnableFeature::Read(read)) | Some(RunnableFeature::Continuing(ContinuingRead { read, .. }))) =
            self.ports().features.get(need.read.as_str())
        else {
            return Err(Thrown::message(format!("Datardo has no read named {}.", need.read)));
        };
        let read_context = Context { feature: need.read.clone(), ..context.clone() };
        let ReadStart::Request(request) = (read.request)(&read_context, &need.args)? else {
            return Err(Thrown::message(format!("{} cannot refuse or ask here.", need.read)));
        };
        let replies = self.send_read(&request, &hook.cancel, None).await?;
        Ok((read.parse)(&replies, &need.args)?)
    }
}
