//! The MongoDB engine.

use crate::engine::{Client, Engine};
use crate::error::EngineError;
use crate::settings::ClientSettings;
use datardo_shared::engine_request::EngineName;
use futures_util::future::BoxFuture;
use tokio_util::sync::CancellationToken;

/// The MongoDB engine.
#[derive(Clone, Copy, Default, Debug)]
pub struct MongoEngine;

impl Engine for MongoEngine {
    fn name(&self) -> EngineName {
        EngineName::Mongodb
    }

    fn open<'a>(
        &'a self,
        _settings: &'a ClientSettings,
        _cancel: &'a CancellationToken,
    ) -> BoxFuture<'a, Result<Client, EngineError>> {
        Box::pin(async { Err(EngineError::new("todo")) })
    }
}
