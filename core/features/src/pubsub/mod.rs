//! Ported from `src/features/pubsub/index.ts`
//!
//! The Pub/Sub pages of Redis (`src/features/pubsub`): the Operations and the Reads of the area, as the runner starts
//! them. Derivations and views are not listed.

pub mod channels;
pub mod clear;
pub mod commands;
pub mod copy;
pub mod event_rows;
pub mod export;
pub mod filter;
pub mod follow_oplog;
pub mod keep;
pub mod messages;
pub mod oplog_event;
pub mod pause;
pub mod publish;
pub mod reconnect;
pub mod show;
pub mod subscribe;
pub mod subscriptions;
pub mod text;
pub mod types;
pub mod unsubscribe;

#[cfg(test)]
pub(crate) mod testing;

use datardo_shared::feature::{OperationFeature, RunnableFeature};

/// The features of this area the runner can start.
#[must_use]
pub fn features() -> Vec<RunnableFeature> {
    vec![
        RunnableFeature::Operation(OperationFeature { id: "pubsub.show", plan: show::plan }),
        RunnableFeature::Operation(OperationFeature { id: "pubsub.subscribe", plan: subscribe::plan }),
        RunnableFeature::Operation(OperationFeature { id: "pubsub.unsubscribe", plan: unsubscribe::plan }),
        RunnableFeature::Operation(OperationFeature { id: "pubsub.pause", plan: pause::plan }),
        RunnableFeature::Operation(OperationFeature { id: "pubsub.clear", plan: clear::plan }),
        RunnableFeature::Operation(OperationFeature { id: "pubsub.copy", plan: copy::plan }),
        RunnableFeature::Operation(OperationFeature { id: "pubsub.export", plan: export::plan }),
        RunnableFeature::Operation(OperationFeature { id: "pubsub.publish", plan: publish::plan }),
        RunnableFeature::Operation(OperationFeature { id: "pubsub.reconnect", plan: reconnect::plan }),
        RunnableFeature::Operation(OperationFeature { id: "pubsub.follow-oplog", plan: follow_oplog::plan }),
        RunnableFeature::Continuing(channels::CHANNELS),
        RunnableFeature::Read(export::FILE_READ),
    ]
}
