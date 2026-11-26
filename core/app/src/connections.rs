//! The connections in the core: `connections.json` and the secret storage loaded at start into the app's state, the
//! one client of each connected connection, and reconnecting after a drop (connection.reconnect). Secrets are read
//! here and given to the engines only; the state gets which secrets are saved, never their values (R14.3). Ported
//! from `src/main/connections.ts`.

use crate::known_hosts::host_key_check;
use crate::services::Services;
use datardo_engines::{ClientSettings, ClientSsh, ClientThrough, ClientTls, EngineError, TunnelTarget};
use datardo_features::connection::connect::REDIS_CONNECT_MS;
use datardo_features::connection::reconnect::{NextAttempt, next_attempt};
use datardo_features::connection::secrets::secret_keys;
use datardo_features::connection::ssh_tunnel_target::{through_tunnel, tunnel_target};
use datardo_features::connection::string_secrets::{SecretsMode, StringSecrets, with_secrets, without_secrets};
use datardo_features::connection::text::connect_text;
use datardo_features::connection::tls_in_uri::set_options;
use datardo_features::connection::types::OptionSecrets;
use datardo_features::console::types::console_owner;
use datardo_features::nav::text::connection as nav_connection_text;
use datardo_runner::Thrown;
use datardo_runner::notify::Notice;
use datardo_runner::ports::{CancellationToken, StateHolder};
use datardo_shared::connection::{
    ConnectionDraft, ConnectionStateName, ConnectionView, SavedConnection, SecretChange, SecretsSaved, SshSettings,
    TlsSettings,
};
use datardo_shared::engine_request::EngineName;
use datardo_shared::feature::{Level, NotificationAction, StartedBy};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use datardo_shared::state::AppEvent;
use datardo_shared::state::connections::{ConnectionsEvent, connection_state};
use datardo_shared::state::runner::LogKind;
use datardo_shared::target::Target;
use datardo_storage::Secret;
use datardo_storage::connections::with_connections;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

/// What a file of a newer version answers a change of the connections.
const NEWER_CONNECTIONS: &str = "This data was written by a newer version of Datardo. Changes to the connections are not saved until Datardo is updated.";

/// What a file of a newer version answers a change of the passwords.
const NEWER_PASSWORDS: &str = "This data was written by a newer version of Datardo. Changes to the passwords are not saved until Datardo is updated.";

/// An error of the engines as the runner gives it to `runner.error`.
#[must_use]
pub fn thrown(error: &EngineError) -> Thrown {
    Thrown::Error(error.to_json())
}

/// Changes the connections part of the app's state.
pub fn dispatch(services: &Services, event: ConnectionsEvent) {
    services.state.dispatch(AppEvent::Connections(event));
}

/// The saved connections.
#[must_use]
pub fn saved_connections(services: &Services) -> Vec<SavedConnection> {
    services.connections.read(|file| file.connections.clone())
}

/// A saved connection by its id.
#[must_use]
pub fn find_connection(services: &Services, id: &ConnectionId) -> Option<SavedConnection> {
    services.connections.read(|file| file.connections.iter().find(|each| &each.id == id).cloned())
}

/// The connection string of a connection with its secrets, when the secret storage has it.
#[must_use]
pub fn full_connection_string(services: &Services, id: &ConnectionId) -> Option<Secret> {
    services.secrets.get(&secret_keys(id.as_str()).string)
}

/// The secrets of a connection that are not in its connection string, as `connection/<id>/options` keeps them.
#[must_use]
pub fn option_secrets(services: &Services, id: &ConnectionId) -> OptionSecrets {
    // Not what Datardo writes: read as no secret.
    services
        .secrets
        .get(&secret_keys(id.as_str()).options)
        .and_then(|text| serde_json::from_str(text.expose()).ok())
        .unwrap_or_default()
}

fn is_set(value: Option<&String>) -> bool {
    value.is_some_and(|value| !value.is_empty())
}

fn secrets_saved(services: &Services, id: &ConnectionId) -> SecretsSaved {
    let full = full_connection_string(services, id);
    let secrets =
        full.as_ref().map(|full| without_secrets(full.expose(), SecretsMode::Shown).secrets).unwrap_or_default();
    let options = option_secrets(services, id);
    SecretsSaved {
        connection_string: full.is_some(),
        password: secrets.password.is_some(),
        secret_options: secrets.options.iter().filter(|(_, value)| !value.is_empty()).map(|(k, _)| k.clone()).collect(),
        key_password: is_set(options.key_password.as_ref()),
        ssh_password: is_set(options.ssh_password.as_ref()),
        passphrase: is_set(options.passphrase.as_ref()),
    }
}

/// A saved connection as the state shows it: its address without secrets, which secrets are saved.
#[must_use]
pub fn view_of(services: &Services, connection: &SavedConnection) -> ConnectionView {
    let address = full_connection_string(services, &connection.id)
        .map(|full| without_secrets(full.expose(), SecretsMode::Shown).connection_string);
    ConnectionView { saved: connection.clone(), address, secrets: secrets_saved(services, &connection.id) }
}

/// The saved connection a client belongs to: the connection itself, or the one whose console it is.
fn owner_of(id: &ConnectionId) -> ConnectionId {
    console_owner(id).unwrap_or_else(|| id.clone())
}

/// The name of a connection for the messages, the console's client named as its connection; its id when not saved.
#[must_use]
pub fn connection_name(services: &Services, id: &ConnectionId) -> String {
    find_connection(services, &owner_of(id)).map_or_else(|| id.to_string(), |connection| connection.name)
}

/// Whether a connection is read-only now (D14); the console's client is as read-only as its connection.
#[must_use]
pub fn is_read_only(services: &Services, id: &ConnectionId) -> bool {
    find_connection(services, &owner_of(id)).is_some_and(|connection| connection.read_only)
}

/// Saves the connections.
///
/// # Errors
/// When the file is of a newer version (R15.3).
pub fn write_connections(services: &Services, connections: Vec<SavedConnection>) -> Result<(), Thrown> {
    if services.connections.change(|file| with_connections(file, connections)) {
        Ok(())
    } else {
        Err(Thrown::message(NEWER_CONNECTIONS))
    }
}

/// Saves one connection, new or changed, and shows it.
///
/// # Errors
/// As [`write_connections`].
pub fn write_connection(services: &Services, connection: SavedConnection) -> Result<(), Thrown> {
    let mut others = saved_connections(services);
    match others.iter_mut().find(|each| each.id == connection.id) {
        Some(known) => *known = connection.clone(),
        None => others.push(connection.clone()),
    }
    write_connections(services, others)?;
    let view = view_of(services, &connection);
    dispatch(services, ConnectionsEvent::Saved { connection: Box::new(view) });
    Ok(())
}

fn changed(change: &SecretChange, before: Option<&str>) -> Option<String> {
    match change {
        SecretChange::Keep => before.map(str::to_owned),
        SecretChange::Replace { value } => (!value.is_empty()).then(|| value.clone()),
        SecretChange::Drop => None,
    }
}

fn string_with_secrets(services: &Services, id: Option<&ConnectionId>, draft: &ConnectionDraft) -> String {
    let before = id
        .and_then(|id| full_connection_string(services, id))
        .map(|previous| without_secrets(previous.expose(), SecretsMode::Removed).secrets)
        .unwrap_or_default();
    let password = changed(&draft.password, before.password.as_deref());
    let kept: Vec<(&String, Option<String>)> = draft
        .secret_options
        .iter()
        .map(|(name, change)| (name, changed(change, before.options.get(name).map(String::as_str))))
        .collect();
    let options: BTreeMap<String, String> =
        kept.iter().filter_map(|(name, value)| value.clone().map(|value| ((*name).clone(), value))).collect();
    let dropped: Vec<(&str, Option<String>)> = kept
        .iter()
        .filter(|(name, value)| value.is_none() && name.as_str() != "AWS_SESSION_TOKEN")
        .map(|(name, _)| (name.as_str(), None))
        .collect();
    let full = with_secrets(&draft.address, &StringSecrets { password, options });
    if dropped.is_empty() { full } else { set_options(&full, &dropped) }
}

fn options_of_draft(services: &Services, id: Option<&ConnectionId>, draft: &ConnectionDraft) -> OptionSecrets {
    let before = id.map(|id| option_secrets(services, id)).unwrap_or_default();
    OptionSecrets {
        key_password: changed(&draft.key_password, before.key_password.as_deref()),
        ssh_password: changed(&draft.ssh_password, before.ssh_password.as_deref()),
        passphrase: changed(&draft.passphrase, before.passphrase.as_deref()),
    }
}

fn is_empty(options: &OptionSecrets) -> bool {
    options.key_password.is_none() && options.ssh_password.is_none() && options.passphrase.is_none()
}

fn keep_secrets(
    services: &Services,
    id: &ConnectionId,
    connection_string: String,
    options: &OptionSecrets,
) -> Result<(), Thrown> {
    let keys = secret_keys(id.as_str());
    let failed = |error: datardo_storage::secrets::CipherError| Thrown::message(error.0);
    let written = services.secrets.set(&keys.string, Secret::new(connection_string)).map_err(failed)?
        && if is_empty(options) {
            services.secrets.delete(&[&keys.options])
        } else {
            let text = serde_json::to_string(options).map_err(|error| Thrown::message(error.to_string()))?;
            services.secrets.set(&keys.options, Secret::new(text)).map_err(failed)?
        };
    if written { Ok(()) } else { Err(Thrown::message(NEWER_PASSWORDS)) }
}

/// Keeps the secrets the draft says, the kept ones as they were: `connection/<id>/string` and `/options`.
///
/// # Errors
/// When a secret cannot be encrypted, or the file is of a newer version.
pub fn write_secrets(services: &Services, id: &ConnectionId, draft: &ConnectionDraft) -> Result<(), Thrown> {
    let options = options_of_draft(services, Some(id), draft);
    keep_secrets(services, id, string_with_secrets(services, Some(id), draft), &options)
}

/// Keeps a connection string and the other secrets of a connection as they are given (import, duplicate).
///
/// # Errors
/// As [`write_secrets`].
pub fn write_given_secrets(
    services: &Services,
    id: &ConnectionId,
    connection_string: String,
    options: &OptionSecrets,
) -> Result<(), Thrown> {
    let given = |value: &Option<String>| value.clone().filter(|value| !value.is_empty());
    let kept = OptionSecrets {
        key_password: given(&options.key_password),
        ssh_password: given(&options.ssh_password),
        passphrase: given(&options.passphrase),
    };
    keep_secrets(services, id, connection_string, &kept)
}

/// Deletes every secret of a connection.
pub fn delete_secrets(services: &Services, id: &ConnectionId) {
    let keys = secret_keys(id.as_str());
    services.secrets.delete(&[&keys.string, &keys.options]);
}

/// What reaches the server: the engine, TLS and the SSH tunnel.
struct Reach<'a> {
    engine: EngineName,
    tls: Option<&'a TlsSettings>,
    ssh: Option<&'a SshSettings>,
}

fn port_of(port: f64) -> u16 {
    if (0.0..=65535.0).contains(&port) {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let port = port as u16;
        port
    } else {
        0
    }
}

fn settings_of(
    services: &Arc<Services>,
    reach: &Reach<'_>,
    connection_string: String,
    secrets: &OptionSecrets,
    connect_timeout_ms: u64,
    started_by: StartedBy,
) -> ClientSettings {
    let engine = reach.engine;
    let mut settings = ClientSettings::new(engine, connection_string.clone(), connect_timeout_ms);
    settings.tls = reach
        .tls
        .map(|tls| ClientTls { settings: tls.clone(), certificate_key_file_password: secrets.key_password.clone() });
    if let Some(ssh) = reach.ssh {
        settings.ssh = Some(ClientSsh {
            settings: ssh.clone(),
            password: secrets.ssh_password.clone(),
            passphrase: secrets.passphrase.clone(),
        });
        settings.through = Some(match tunnel_target(engine, &connection_string) {
            Err(problem) => ClientThrough {
                target: TunnelTarget { host: String::new(), port: 0 },
                connection_string: Arc::new(move |_| connection_string.clone()),
                problem: Some(problem.problem),
            },
            Ok(target) => ClientThrough {
                target: TunnelTarget { host: target.host, port: port_of(target.port) },
                connection_string: Arc::new(move |local| through_tunnel(engine, &connection_string, u32::from(local))),
                problem: None,
            },
        });
        settings.host_key = Some(host_key_check(services, started_by));
    }
    settings
}

/// What a client of the connection is opened with, secrets included; `None` when its connection string is lost. A
/// host key that is not known is asked only when a person started it.
#[must_use]
pub fn client_settings(
    services: &Arc<Services>,
    connection: &SavedConnection,
    connect_timeout_ms: u64,
    started_by: StartedBy,
) -> Option<ClientSettings> {
    let connection_string = full_connection_string(services, &connection.id)?;
    let reach = Reach { engine: connection.engine, tls: connection.tls.as_ref(), ssh: connection.ssh.as_ref() };
    let secrets = option_secrets(services, &connection.id);
    Some(settings_of(services, &reach, connection_string.expose().to_owned(), &secrets, connect_timeout_ms, started_by))
}

/// What a client is opened with to try a form: the draft, with the saved secrets where the form keeps them.
#[must_use]
pub fn draft_settings(
    services: &Arc<Services>,
    id: Option<&ConnectionId>,
    draft: &ConnectionDraft,
    connect_timeout_ms: u64,
) -> ClientSettings {
    let reach = Reach { engine: draft.engine, tls: draft.tls.as_ref(), ssh: draft.ssh.as_ref() };
    let connection_string = string_with_secrets(services, id, draft);
    let secrets = options_of_draft(services, id, draft);
    settings_of(services, &reach, connection_string, &secrets, connect_timeout_ms, StartedBy::User)
}

fn state_now(services: &Services, id: &ConnectionId) -> ConnectionStateName {
    connection_state(&services.state.get().connections, id)
}

/// Whether an error ends the attempts at once: a wrong password, a refusal of connecting, a host key not trusted.
#[must_use]
pub fn ends_the_attempts(error: &Thrown) -> bool {
    let message = error.text();
    let lower = message.to_lowercase();
    let starts_with_word = |word: &str| {
        lower.starts_with(word)
            && lower[word.len()..].chars().next().is_none_or(|next| !(next.is_alphanumeric() || next == '_'))
    };
    match error.code() {
        Some(Json::Number(code)) if code.as_f64() == Some(18.0) => return true,
        Some(Json::String(code)) if code.starts_with("connection.connect/") => return true,
        _ => {}
    }
    ["wrongpass", "noauth", "noperm"].iter().any(|word| starts_with_word(word))
        || lower.contains("authentication failed")
        || lower.contains("host key")
}

/// The attempts stopped: the state is **failed**, and a notification says so with **Reconnect**.
fn gave_up(services: &Services, id: &ConnectionId, reason: &str) {
    dispatch(
        services,
        ConnectionsEvent::State {
            connection: id.clone(),
            state: ConnectionStateName::Failed,
            reason: Some(reason.to_owned()),
            server: None,
        },
    );
    let mut notice =
        Notice::new("connection.reconnect", Level::Error, connect_text::lost(&connection_name(services, id), reason));
    notice.actions = Some(vec![NotificationAction {
        label: nav_connection_text::RECONNECT.to_owned(),
        element: Some("connection.reconnect@notification".to_owned()),
        feature: "connection.reconnect".into(),
        target: Target::Connection { connection: id.clone() },
        args: None,
    }]);
    services.notify(notice);
}

/// Tries again after a drop, waiting longer each time, and gives up after 5 minutes (connection.reconnect).
async fn reconnect(services: Arc<Services>, id: ConnectionId, dropped_at: f64, first_reason: String) {
    let mut reason = first_reason;
    for attempts in 0.. {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let since = (services.now() - dropped_at).max(0.0) as u64;
        let wait = match next_attempt(attempts, since) {
            NextAttempt::GiveUp => {
                gave_up(&services, &id, &reason);
                return;
            }
            NextAttempt::Wait(wait) => wait,
        };
        tokio::time::sleep(Duration::from_millis(wait)).await;
        let Some(connection) = find_connection(&services, &id) else { return };
        if state_now(&services, &id) != ConnectionStateName::Reconnecting {
            return;
        }
        // A reconnection asks nothing: a host key that changed meanwhile ends the attempts.
        let Some(settings) = client_settings(&services, &connection, REDIS_CONNECT_MS, StartedBy::Task) else {
            gave_up(&services, &id, &reason);
            return;
        };
        let cancel = CancellationToken::new();
        let limit = cancel.clone();
        let timer = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(REDIS_CONNECT_MS * 2)).await;
            limit.cancel();
        });
        let connected = services.engines.connect(&id, &settings, &cancel).await;
        timer.abort();
        match connected {
            Ok(()) => {
                if state_now(&services, &id) != ConnectionStateName::Reconnecting {
                    // Disconnected, or connected by the user, while this attempt ran.
                    return;
                }
                dispatch(
                    &services,
                    ConnectionsEvent::State {
                        connection: id.clone(),
                        state: ConnectionStateName::Connected,
                        reason: None,
                        server: None,
                    },
                );
                return;
            }
            Err(error) => {
                let error = thrown(&error);
                reason = error.text();
                if ends_the_attempts(&error) {
                    gave_up(&services, &id, &reason);
                    return;
                }
            }
        }
    }
}

/// The client of a connection was lost, or the ping of the current one had no answer (connection.state): the state is
/// **reconnecting…**, the drop is written once in the Log, and the attempts start (connection.reconnect).
pub fn dropped(services: &Arc<Services>, id: &ConnectionId, reason: &str) {
    if find_connection(services, id).is_none() || state_now(services, id) == ConnectionStateName::Reconnecting {
        return;
    }
    dispatch(
        services,
        ConnectionsEvent::State {
            connection: id.clone(),
            state: ConnectionStateName::Reconnecting,
            reason: Some(reason.to_owned()),
            server: None,
        },
    );
    services.log_on(
        "connection.reconnect",
        LogKind::Error,
        format!("lost {}: {reason}", connection_name(services, id)),
        Some(id.to_string()),
    );
    tokio::spawn(reconnect(Arc::clone(services), id.clone(), services.now(), reason.to_owned()));
}

/// Loads the connections and the secret storage into the app's state, and reads once the Electron application's
/// secrets; from then on a client lost by itself is reconnected.
pub fn load(services: &Arc<Services>, electron: impl FnOnce() -> datardo_storage::electron::ElectronScheme) {
    crate::areas::tell_how_found(services, services.connections.load(), "the connections", "connection.save");
    crate::areas::tell_how_found(services, services.secrets.load(), "the passwords", "connection.save");
    if let Some(imported) = services.secrets.import_electron(electron) {
        // Only how many: never a key's value, and not the keys, which name the connections.
        if !imported.read.is_empty() {
            services.log(
                "connection.secrets",
                LogKind::Info,
                format!("{} passwords of the Electron application were read once.", imported.read.len()),
            );
        }
        if !imported.unread.is_empty() {
            services.log(
                "connection.secrets",
                LogKind::Error,
                format!(
                    "{} passwords of the Electron application could not be read: their connections ask for them again.",
                    imported.unread.len()
                ),
            );
        }
    }
    let saved = saved_connections(services).iter().map(|each| view_of(services, each)).collect();
    dispatch(
        services,
        ConnectionsEvent::Loaded {
            saved,
            keychain: services.secrets.is_saved(),
            read_only_file: !services.connections.is_writable(),
        },
    );
    services.stores.add(Arc::clone(&services.connections) as Arc<dyn crate::stores::Flushable>);
    services.stores.add(Arc::clone(&services.secrets) as Arc<dyn crate::stores::Flushable>);
    let weak = Arc::downgrade(services);
    let subscription = services.engines.on_drop(Arc::new(move |id: &ConnectionId, reason: &str| {
        if let Some(services) = weak.upgrade() {
            dropped(&services, id, reason);
        }
    }));
    // The engines hear their drops for as long as Datardo runs.
    std::mem::forget(subscription);
}

#[cfg(test)]
mod tests {
    use super::*;

    mod the_attempts {
        use super::*;

        #[test]
        fn end_at_once_on_a_wrong_password_a_refusal_or_a_host_key() {
            assert!(ends_the_attempts(&Thrown::with_code("Authentication failed.", 18)));
            assert!(ends_the_attempts(&Thrown::message("WRONGPASS invalid username-password pair")));
            assert!(ends_the_attempts(&Thrown::with_code("old", "connection.connect/unsupported")));
            assert!(ends_the_attempts(&Thrown::message("The host key of bastion was not trusted.")));
            assert!(!ends_the_attempts(&Thrown::message("connect ECONNREFUSED 127.0.0.1:27017")));
            assert!(!ends_the_attempts(&Thrown::message("NOAUTHX something")));
        }
    }
}
