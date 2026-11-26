//! What follows a plan, or a read the user started (`runner.run`, "After"): notify, read the open pages again, open a
//! page, copy, start another feature, write a line in the Log, keep a value until Datardo quits. Ported from
//! `src/runner/after.ts`.

use crate::log::LogEntry;
use crate::notify::{Notice, remember};
use crate::ports::CancellationToken;
use crate::runtime::Runner;
use crate::start::StartOptions;
use crate::thrown::Thrown;
use datardo_shared::bridge::Intent;
use datardo_shared::feature::{After, Context};
use datardo_shared::state::AppEvent;
use datardo_shared::state::runner::{LogKind, RunnerEvent};
use serde_json::json;
use std::sync::Arc;

/// The action of the nav area that shows a page in the main island.
const SHOW_PAGE_ACTION: &str = "nav.show-page";

/// The action of the runner area that copies a text to the clipboard.
pub const COPY_ACTION: &str = "runner.copy";

impl Runner {
    /// Carries out what follows, in order; a failure of one is written in the Log and does not undo the plan (R4.5).
    /// A feature it starts is started as by the user, with nothing else that cancels it.
    pub async fn carry_out_after(self: &Arc<Self>, context: &Context, afters: &[After]) {
        for after in afters {
            if let Err(error) = self.carry_out_one(context, after).await {
                self.log(vec![LogEntry::new(
                    context.feature.as_str(),
                    LogKind::Error,
                    format!("what follows failed: {}", error.text()),
                )]);
            }
        }
    }

    async fn carry_out_one(self: &Arc<Self>, context: &Context, after: &After) -> Result<(), Thrown> {
        let state = &self.ports().state;
        match after {
            After::Notify { level, text, actions, details, element } => {
                self.notify(Notice {
                    details: details.clone(),
                    actions: actions.clone(),
                    element: element.clone(),
                    ..Notice::new(context.feature.as_str(), *level, text.clone())
                });
            }
            After::Refresh { connection } => {
                state.dispatch(AppEvent::Runner(RunnerEvent::RefreshAsked { connection: connection.clone() }));
            }
            After::Start { feature, target, args } => {
                let intent =
                    Intent { feature: feature.clone(), target: target.clone(), place: None, args: args.clone() };
                self.start(intent, StartOptions::default()).await;
            }
            After::Copy { text } => {
                if let Some(copy) = self.ports().app_actions.get(COPY_ACTION) {
                    copy(json!({ "text": text }), CancellationToken::new(), None).await?;
                }
            }
            After::Open { page, at } => {
                state.dispatch(AppEvent::Runner(RunnerEvent::PageOpened { page: page.clone(), at: at.clone() }));
                if let Some(show) = self.ports().app_actions.get(SHOW_PAGE_ACTION) {
                    show(json!({ "page": page }), CancellationToken::new(), None).await?;
                }
            }
            After::Log { text } => {
                self.log(vec![LogEntry::new(context.feature.as_str(), LogKind::Info, text.clone())]);
            }
            After::Remember { key, value } => remember(state.as_ref(), key, value.clone()),
        }
        Ok(())
    }
}
