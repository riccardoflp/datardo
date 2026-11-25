//! One request of MongoDB as the engine's methods receive it: the client and the database, the arguments already out
//! of Extended JSON, what the client keeps, the page size, and the session it runs in. Ported from
//! `src/engines/mongodb/call.ts`.
//!
//! Every command is sent as the server's own command, so that each option reaches the server as given. What the
//! driver of the TypeScript engine added by itself is added here: the read preference, read concern and write concern
//! of the connection string, outside a transaction, and the time limit as `maxTimeMS` on the commands that read.

use crate::error::EngineError;
use crate::mongodb::errors::error_of;
use crate::mongodb::forms::read_preference_of;
use crate::mongodb::handles::Handles;
use bson::{Bson, Document};
use datardo_shared::engine_request::MongoRequest;
use futures_util::StreamExt;
use mongodb::options::SelectionCriteria;
use mongodb::{Client, ClientSession, Database};
use std::sync::Arc;
use tokio::sync::{Mutex, OwnedMutexGuard};
use tokio_util::sync::CancellationToken;

/// A session of a playground, and whether a transaction of it is open: the driver does not say.
pub(crate) struct KeptSession {
    /// The driver's session.
    pub(crate) session: ClientSession,
    /// Whether a transaction is open.
    pub(crate) in_transaction: bool,
}

/// A session kept by the client, which a request locks while it runs in it.
pub(crate) type SharedSession = Arc<Mutex<KeptSession>>;

/// A request being carried out.
pub(crate) struct Call<'a> {
    /// The client.
    pub(crate) client: &'a Client,
    /// The request's database.
    pub(crate) db: Database,
    /// The request.
    pub(crate) request: &'a MongoRequest,
    /// The arguments, their BSON types kept.
    pub(crate) args: Vec<Bson>,
    /// What the client keeps.
    pub(crate) handles: &'a Handles,
    /// How many documents a method that returns many gives at most (R9.2).
    pub(crate) limit: usize,
    /// The session the request names, to keep with what outlives it.
    pub(crate) shared_session: Option<SharedSession>,
    /// The same session, locked for the request.
    pub(crate) session: Option<OwnedMutexGuard<KeptSession>>,
    /// The request's token.
    pub(crate) cancel: &'a CancellationToken,
}

impl Call<'_> {
    /// The argument at `index`.
    pub(crate) fn arg(&self, index: usize) -> Option<&Bson> {
        self.args.get(index)
    }

    /// The request's collection, when it names one.
    pub(crate) fn collection(&self) -> Option<&str> {
        self.request.collection.as_deref()
    }

    /// Whether the request runs in a transaction, where the concerns and read preference are the transaction's.
    pub(crate) fn in_transaction(&self) -> bool {
        self.session.as_ref().is_some_and(|kept| kept.in_transaction)
    }

    /// The time limit of the request, when it has one: `0`, as for the TypeScript driver, is none.
    pub(crate) fn time_limit_ms(&self) -> Option<u64> {
        self.request.time_limit_ms.filter(|ms| *ms > 0)
    }

    /// The read preference of a read: the one its options give, else the connection's, outside a transaction.
    ///
    /// # Errors
    /// When the options give one that is not a read preference.
    pub(crate) fn read_criteria(&self, options: &Document) -> Result<Option<SelectionCriteria>, EngineError> {
        if let Some(given) = read_preference_of(options.get("readPreference"))? {
            return Ok(Some(given));
        }
        Ok(if self.in_transaction() { None } else { self.db.selection_criteria().cloned() })
    }

    /// Adds the connection's read concern to a read that gives none, outside a transaction.
    pub(crate) fn inherit_read_concern(&self, command: &mut Document) {
        if self.in_transaction() || command.contains_key("readConcern") {
            return;
        }
        if let Some(Ok(concern)) = self.db.read_concern().map(bson::serialize_to_bson) {
            command.insert("readConcern", concern);
        }
    }

    /// Adds the connection's write concern to a write that gives none, outside a transaction.
    pub(crate) fn inherit_write_concern(&self, command: &mut Document) {
        if self.in_transaction() || command.contains_key("writeConcern") {
            return;
        }
        if let Some(Ok(concern)) = self.db.write_concern().map(bson::serialize_to_bson)
            && !matches!(&concern, Bson::Document(fields) if fields.is_empty())
        {
            command.insert("writeConcern", concern);
        }
    }

    /// Adds the request's time limit to a command that reads, as `maxTimeMS`, unless it gives its own.
    pub(crate) fn time_limited(&self, command: &mut Document) {
        if let Some(ms) = self.time_limit_ms()
            && !command.contains_key("maxTimeMS")
        {
            command.insert("maxTimeMS", i64::try_from(ms).unwrap_or(i64::MAX));
        }
    }

    /// Runs a command on `db`, in the request's session when it names one.
    ///
    /// # Errors
    /// The server's error, its facts kept.
    pub(crate) async fn command_on(
        &mut self,
        db: &Database,
        command: Document,
        criteria: Option<SelectionCriteria>,
    ) -> Result<Document, EngineError> {
        let mut action = db.run_command(command);
        if let Some(criteria) = criteria {
            action = action.selection_criteria(criteria);
        }
        let reply = match self.session.as_deref_mut() {
            Some(kept) => action.session(&mut kept.session).await,
            None => action.await,
        };
        reply.map_err(|error| error_of(&error))
    }

    /// Runs a command on the request's database.
    ///
    /// # Errors
    /// The server's error, its facts kept.
    pub(crate) async fn command(
        &mut self,
        command: Document,
        criteria: Option<SelectionCriteria>,
    ) -> Result<Document, EngineError> {
        let db = self.db.clone();
        self.command_on(&db, command, criteria).await
    }

    /// The documents of a command that opens a cursor (`find`, `aggregate`, `listCollections`), at most `limit`; the
    /// cursor is closed after.
    ///
    /// # Errors
    /// The server's error, its facts kept.
    pub(crate) async fn documents_on(
        &mut self,
        db: &Database,
        command: Document,
        criteria: Option<SelectionCriteria>,
        limit: usize,
    ) -> Result<Vec<Document>, EngineError> {
        let mut action = db.run_cursor_command(command);
        if let Some(criteria) = criteria {
            action = action.selection_criteria(criteria);
        }
        let mut documents = Vec::new();
        match self.session.as_deref_mut() {
            Some(kept) => {
                let mut cursor = action.session(&mut kept.session).await.map_err(|error| error_of(&error))?;
                while documents.len() < limit {
                    match cursor.next(&mut kept.session).await {
                        Some(document) => documents.push(document.map_err(|error| error_of(&error))?),
                        None => break,
                    }
                }
            }
            None => {
                let mut cursor = action.await.map_err(|error| error_of(&error))?;
                while documents.len() < limit {
                    match cursor.next().await {
                        Some(document) => documents.push(document.map_err(|error| error_of(&error))?),
                        None => break,
                    }
                }
            }
        }
        Ok(documents)
    }

    /// The documents of a command that opens a cursor, on the request's database.
    ///
    /// # Errors
    /// The server's error, its facts kept.
    pub(crate) async fn documents(
        &mut self,
        command: Document,
        criteria: Option<SelectionCriteria>,
    ) -> Result<Vec<Document>, EngineError> {
        let db = self.db.clone();
        let limit = self.limit;
        self.documents_on(&db, command, criteria, limit).await
    }
}

/// Documents as one BSON array.
pub(crate) fn array_of(documents: Vec<Document>) -> Bson {
    Bson::Array(documents.into_iter().map(Bson::Document).collect())
}
