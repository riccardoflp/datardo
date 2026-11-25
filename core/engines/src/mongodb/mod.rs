//! The MongoDB engine (D8, D11): opens a client of the driver with the TLS settings of the connection, carries out
//! requests through it with values that keep their BSON types, and says when it finds no server any more. Ported from
//! `src/engines/mongodb/index.ts`.
//!
//! The replies are canonical Extended JSON as the TypeScript engine gave them: no value is promoted, every BSON type
//! is kept, and the numbers the driver made (counts, `ok: 1`) are those JavaScript wrote.

pub(crate) mod call;
mod change_streams;
mod collection_methods;
mod commands;
mod database_methods;
pub mod ejson;
pub mod errors;
pub mod forms;
mod gridfs;
pub(crate) mod handles;
mod index_methods;
mod kept_cursors;
mod methods;
mod sessions;
pub mod unwritable;
mod writes;

pub use change_streams::{MOST_AWAIT_MS, WATCH_WAIT_MS};
pub use ejson::{bson_bytes, document_of_bytes, from_extended, new_object_id, to_canonical};
pub use handles::MOST_KEPT;
pub use methods::MOST_DOCUMENTS;
pub use writes::upserted_id;

use crate::engine::{Client, DropListener, Drops, Engine, EngineClient, EngineReply, cancellable};
use crate::error::EngineError;
use crate::mongodb::errors::error_of;
use crate::mongodb::handles::Handles;
use crate::settings::{ClientSettings, ClientTls};
use crate::transport::mask::{masked_error, secrets_of};
use crate::transport::tunnel::open_direct_or_through;
use bson::doc;
use datardo_shared::engine_request::{EngineName, EngineRequest};
use futures_util::future::BoxFuture;
use mongodb::ServerType;
use mongodb::event::EventHandler;
use mongodb::event::sdam::{SdamEvent, TopologyDescription};
use mongodb::options::{ClientOptions, ReadPreference, SelectionCriteria, Tls, TlsOptions};
use std::sync::Arc;
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// The name the server sees for Datardo's clients (`connection.connect`).
pub const APP_NAME: &str = "datardo";

/// What the drop of a deployment says.
const NO_SERVER: &str = "No server of the deployment answers.";

/// MongoDB's TLS options: each file and exception that is set (`connection.connect`). The driver checks the host's
/// name only with its certificate: allowing any host's name allows any certificate.
fn tls_options(tls: &ClientTls) -> TlsOptions {
    let mut options = TlsOptions::default();
    options.ca_file_path = tls.settings.ca_file.as_ref().map(Into::into);
    options.cert_key_file_path = tls.settings.certificate_key_file.as_ref().map(Into::into);
    options.tls_certificate_key_file_password = tls
        .certificate_key_file_password
        .as_ref()
        .filter(|password| !password.is_empty())
        .map(|password| password.as_bytes().to_vec());
    let any_certificate = tls.settings.allow_invalid_certificates == Some(true);
    let any_host = tls.settings.allow_invalid_hostnames == Some(true);
    if any_certificate || any_host {
        options.allow_invalid_certificates = Some(true);
    }
    options
}

/// Whether a description of the deployment knows a server.
fn knows_a_server(description: &TopologyDescription) -> bool {
    description.servers().values().any(|server| server.server_type() != ServerType::Unknown)
}

/// The options of the client: its name, the time to find a server, TLS. Through a tunnel that makes the TLS itself,
/// the client speaks in clear to the tunnel.
async fn client_options(
    settings: &ClientSettings,
    through_tls: bool,
    drops: &Arc<Drops>,
) -> Result<ClientOptions, EngineError> {
    let mut options = ClientOptions::parse(&settings.connection_string).await.map_err(|error| error_of(&error))?;
    options.app_name = Some(APP_NAME.to_owned());
    options.server_selection_timeout = Some(Duration::from_millis(settings.connect_timeout_ms));
    options.connect_timeout = Some(Duration::from_millis(settings.connect_timeout_ms));
    if through_tls {
        options.tls = Some(Tls::Disabled);
    } else if let Some(tls) = &settings.tls {
        options.tls = Some(Tls::Enabled(tls_options(tls)));
    }
    let drops = Arc::clone(drops);
    options.sdam_event_handler = Some(EventHandler::callback(move |event: SdamEvent| {
        if let SdamEvent::TopologyDescriptionChanged(change) = event
            && knows_a_server(&change.previous_description)
            && !knows_a_server(&change.new_description)
        {
            drops.fire(NO_SERVER);
        }
    }));
    Ok(options)
}

/// A client of MongoDB, what it keeps, and the secrets its errors must not show.
struct MongoClient {
    client: mongodb::Client,
    handles: Handles,
    secrets: Vec<String>,
    drops: Arc<Drops>,
}

impl MongoClient {
    async fn carry_out(&self, request: &EngineRequest, cancel: &CancellationToken) -> Result<EngineReply, EngineError> {
        let EngineRequest::Mongodb(request) = request else {
            return Err(EngineError::new("A Redis command cannot be sent to MongoDB."));
        };
        if cancel.is_cancelled() {
            return Err(crate::error::cancelled());
        }
        methods::carry_out(&self.client, &self.handles, request, cancel)
            .await
            .map(EngineReply::Mongo)
            .map_err(|error| masked_error(error, &self.secrets))
    }
}

impl EngineClient for MongoClient {
    fn send<'a>(
        &'a self,
        request: &'a EngineRequest,
        cancel: &'a CancellationToken,
    ) -> BoxFuture<'a, Result<EngineReply, EngineError>> {
        Box::pin(self.carry_out(request, cancel))
    }

    fn close(&self) -> BoxFuture<'_, ()> {
        Box::pin(async {
            self.drops.silence();
            self.handles.close_all().await;
            self.client.clone().shutdown().immediate(true).await;
        })
    }

    fn on_drop(&self, listener: DropListener) {
        self.drops.listen(listener);
    }
}

/// Opens a client on `settings` and checks that a server answers.
async fn open_client(
    settings: ClientSettings,
    through_tls: bool,
    secrets: Vec<String>,
    cancel: &CancellationToken,
) -> Result<Client, EngineError> {
    let drops = Arc::new(Drops::default());
    let options = client_options(&settings, through_tls, &drops).await?;
    let client = mongodb::Client::with_options(options).map_err(|error| error_of(&error))?;
    let preferred = SelectionCriteria::ReadPreference(ReadPreference::PrimaryPreferred { options: None });
    let ping = async {
        client
            .database("admin")
            .run_command(doc! { "ping": 1 })
            .selection_criteria(preferred)
            .await
            .map_err(|error| error_of(&error))
    };
    if let Err(error) = cancellable(cancel, ping).await {
        drops.silence();
        client.shutdown().immediate(true).await;
        return Err(error);
    }
    Ok(Arc::new(MongoClient { client, handles: Handles::default(), secrets, drops }))
}

/// The MongoDB engine.
#[derive(Clone, Copy, Default, Debug)]
pub struct MongoEngine;

impl Engine for MongoEngine {
    fn name(&self) -> EngineName {
        EngineName::Mongodb
    }

    fn open<'a>(
        &'a self,
        settings: &'a ClientSettings,
        cancel: &'a CancellationToken,
    ) -> BoxFuture<'a, Result<Client, EngineError>> {
        Box::pin(async move {
            let secrets = secrets_of(settings);
            let forward_tls = settings.tls.clone();
            let opened = open_direct_or_through(settings, cancel, forward_tls, |direct, servername| {
                let secrets = secrets.clone();
                async move {
                    let through_tls = servername.is_some() && direct.tls.is_some();
                    open_client(direct, through_tls, secrets, cancel).await
                }
            })
            .await;
            opened.map_err(|error| masked_error(error, &secrets))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use datardo_shared::connection::TlsSettings;

    #[test]
    fn the_tls_options_take_each_file_and_exception_that_is_set() {
        let tls = ClientTls {
            settings: TlsSettings {
                ca_file: Some("/ca.pem".into()),
                certificate_key_file: None,
                allow_invalid_certificates: None,
                allow_invalid_hostnames: None,
            },
            certificate_key_file_password: Some(String::new()),
        };
        let options = tls_options(&tls);
        assert_eq!(options.ca_file_path, Some("/ca.pem".into()));
        assert!(options.cert_key_file_path.is_none());
        assert!(options.tls_certificate_key_file_password.is_none());
        assert!(options.allow_invalid_certificates.is_none());
    }
}
