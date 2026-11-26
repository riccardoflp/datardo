//! Ported from `src/features/pubsub/commands.ts`
//!
//! The commands of the Pub/Sub area, each on the Commands line of its card (R2.3), with the title Go to shows.

use super::text;
use crate::command::{Command, command};

/// The commands of this area, in the order Go to lists them.
#[must_use]
pub fn commands() -> Vec<Command> {
    vec![
        command("pubsub.show", text::commands::SHOW, None),
        command("pubsub.subscribe", text::commands::SUBSCRIBE, None),
        command("pubsub.unsubscribe", text::commands::UNSUBSCRIBE, None),
        command("pubsub.unsubscribe:all", text::commands::UNSUBSCRIBE_ALL, None),
        command("pubsub.pause", text::commands::PAUSE, None),
        command("pubsub.pause:resume", text::commands::RESUME, None),
        command("pubsub.clear", text::commands::CLEAR, None),
        command("pubsub.copy:message", text::commands::COPY_MESSAGE, None),
        command("pubsub.copy:channel", text::commands::COPY_CHANNEL, None),
        command("pubsub.copy:json", text::commands::COPY_JSON, None),
        command("pubsub.copy:command", text::commands::COPY_COMMAND, None),
        command("pubsub.export", text::commands::EXPORT, None),
        command("pubsub.publish", text::commands::PUBLISH, None),
        command("pubsub.follow-oplog", text::commands::FOLLOW, None),
    ]
}
