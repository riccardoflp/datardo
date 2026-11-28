//! The actions of the MCP server's area. Those the runner carries out for app steps: `mcp.start` `{ port }` and
//! `mcp.stop` (`mcp.server`), `mcp.new-token` (`mcp.access-token`), and `mcp.copy-configuration` `{ form }`
//! (`mcp.setup`), which puts the command for Claude Code or the JSON configuration on the clipboard with the token read
//! here, in the core: the token never crosses the bridge, and the plan and the Log never hold it. And those the tools
//! ask, none of which writes to a deployment: `mcp.connect`, `mcp.undo-history`, `mcp.undo-write`, `mcp.open-tab`,
//! `advisor.analyze` and `monitor.sharding`, each feature they start started by the MCP server. Ported from
//! `src/main/actions/mcp.ts` and the tools' actions of `src/main/mcp/index.ts`.

use super::{action, at_once, fields, text};
use crate::mcp::advisor::analyze_for_tool;
use crate::mcp::sharding::sharding_for_tool;
use crate::mcp::{ConfigurationForm, mcp_host};
use crate::services::Services;
use datardo_features::mcp::access_token::NEW_TOKEN_ACTION;
use datardo_features::mcp::deployment_tools::SHARDING_ACTION;
use datardo_features::mcp::read_data::mcp_settings;
use datardo_features::mcp::server::{START_ACTION, STOP_ACTION};
use datardo_features::mcp::setup::COPY_ACTION;
use datardo_features::mcp::tool::read_only::is_tool_tab;
use datardo_features::mcp::tool::undo_replies::{undo_history_reply, undo_write_reply};
use datardo_features::mcp::types::MCP_ACTIONS;
use datardo_runner::ports::{AppAction, CancellationToken, PortFuture, StateHolder};
use datardo_runner::{Runner, StartOptions, Thrown};
use datardo_shared::bridge::{Intent, IntentResult};
use datardo_shared::feature::{ReadNeed, StartedBy};
use datardo_shared::ids::{ConnectionId, FeatureId};
use datardo_shared::json::{Json, to_json};
use datardo_shared::target::Target;
use datardo_storage::undo::{OperationFile, read_operation_file};
use serde_json::json;
use std::sync::Arc;

/// The advice of the Index advisor the tool `index_advice` asks.
const ADVISOR_ACTION: &str = "advisor.analyze";

fn runner_of(services: &Services) -> Result<Arc<Runner>, Thrown> {
    services.runner().ok_or_else(|| Thrown::message("Datardo is not ready yet."))
}

/// Starts a feature as the MCP server does: nothing asks, and the work is cancelled with `cancel`.
fn start_by_mcp(runner: &Arc<Runner>, intent: Intent, cancel: &CancellationToken) -> PortFuture<'static, IntentResult> {
    runner.start(intent, StartOptions { cancel: Some(cancel.clone()), ..StartOptions::by(StartedBy::Mcp) })
}

fn on_connection(feature: FeatureId, connection: ConnectionId, args: Option<Json>) -> Intent {
    Intent { feature, target: Target::Connection { connection }, place: None, args }
}

/// `mcp.start` `{ port }`: listens on the port, or on the port of the settings.
async fn start(services: Arc<Services>, args: Json) -> Result<Json, Thrown> {
    let port = match fields(&args).get("port").and_then(Json::as_f64) {
        Some(port) => port,
        None => f64::from(mcp_settings(&services.state.get().settings).port),
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let Some(port) = (port.fract() == 0.0 && (1.0..=65535.0).contains(&port)).then_some(port as u16) else {
        return Err(Thrown::message(format!("The port {port} is not from 1 to 65535.")));
    };
    let host = Arc::clone(mcp_host(&services)?);
    host.start(port).await.map_err(Thrown::message)?;
    Ok(Json::Null)
}

/// `mcp.copy-configuration` `{ form }`: the command for Claude Code or the JSON configuration, on the clipboard.
fn copy_configuration(services: &Services, args: &Json) -> Result<Json, Thrown> {
    let form = if text(args, "form") == Some("claude") { ConfigurationForm::Claude } else { ConfigurationForm::Json };
    let port = mcp_settings(&services.state.get().settings).port;
    let copy = mcp_host(services)?.configuration(form, port).map_err(Thrown::message)?;
    services.shell.write_clipboard(copy.expose()).map_err(Thrown::message)?;
    Ok(Json::Null)
}

/// `mcp.connect` `{ connection }`: connects as opening it would, started by the MCP server, so that nothing asks.
async fn connect(services: Arc<Services>, args: Json, cancel: CancellationToken) -> Result<Json, Thrown> {
    let id = ConnectionId::from(text(&args, "connection").unwrap_or_default());
    let intent = on_connection(FeatureId::from("connection.connect"), id.clone(), None);
    start_by_mcp(&runner_of(&services)?, intent, &cancel).await;
    Ok(Json::from(if services.engines.is_connected(&id) { "connected" } else { "needs-the-user" }))
}

/// `mcp.open-tab` `{ intent }`: opens the tab, never a console or a playground; says whether the window is hidden.
async fn open_tab(services: Arc<Services>, args: Json, cancel: CancellationToken) -> Result<Json, Thrown> {
    let given = fields(&args).get("intent");
    if !is_tool_tab(given) {
        return Err(Thrown::message("The MCP server opens no such tab."));
    }
    let intent: Intent = serde_json::from_value(given.cloned().unwrap_or_default())
        .map_err(|_| Thrown::message("The MCP server opens no such tab."))?;
    match start_by_mcp(&runner_of(&services)?, intent, &cancel).await {
        IntentResult::Refused { message, .. } | IntentResult::Failed { message, .. } => Err(Thrown::message(message)),
        _ => Ok(json!({ "hidden": services.shell.is_hidden() })),
    }
}

/// `mcp.undo-history` `{ limit }`: the operations of the undo history, newest first.
fn undo_history(services: &Services, args: &Json) -> Json {
    let state = services.state.get();
    let limit = fields(args).get("limit").and_then(Json::as_f64);
    to_json(&undo_history_reply(&state.undo.entries, &state.connections.saved, limit))
}

/// `mcp.undo-write` `{ id, limit }`: what one operation kept.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn undo_write(services: &Services, args: &Json) -> Result<Json, Thrown> {
    let id = text(args, "id").unwrap_or_default();
    let content = match read_operation_file(&services.data_folder, id) {
        Ok(OperationFile::Read(content)) => content,
        Ok(OperationFile::Missing) => return Err(Thrown::message("its file is missing")),
        Ok(OperationFile::Newer(_)) => return Err(Thrown::message("its file is newer")),
        Ok(OperationFile::Damaged) => return Err(Thrown::message("its file is damaged")),
        Err(error) => return Err(Thrown::message(error.to_string())),
    };
    let limit = fields(args).get("limit").and_then(Json::as_f64).map_or(20, |limit| limit.max(0.0) as usize);
    undo_write_reply(&content, limit).map(|reply| to_json(&reply)).map_err(|failure| Thrown::message(failure.message))
}

/// `advisor.analyze` `{ connection, database, collection? }`: the advice of the Index advisor, from reads only.
async fn analyze(services: Arc<Services>, args: Json, cancel: CancellationToken) -> Result<Json, Thrown> {
    let runner = runner_of(&services)?;
    let read = |need: ReadNeed, connection: ConnectionId| {
        start_by_mcp(&runner, on_connection(need.read, connection, Some(need.args)), &cancel)
    };
    analyze_for_tool(&args, &read, services.now()).await.map(|reply| to_json(&reply))
}

/// `monitor.sharding` `{ connection, events }`: the cluster read in full through a mongos, and its recent events.
async fn sharding(services: Arc<Services>, args: Json, cancel: CancellationToken) -> Result<Json, Thrown> {
    let runner = runner_of(&services)?;
    let read = |feature: FeatureId, given: Json, connection: ConnectionId| {
        start_by_mcp(&runner, on_connection(feature, connection, Some(given)), &cancel)
    };
    sharding_for_tool(&args, &read, services.now()).await.map(|reply| to_json(&reply))
}

/// An action that runs on the services, its arguments and its cancel.
type AsyncRun = fn(Arc<Services>, Json, CancellationToken) -> PortFuture<'static, Result<Json, Thrown>>;

/// The actions of this area, by name.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    let with = |run: fn(&Services, &Json) -> Result<Json, Thrown>| {
        let services = Arc::clone(services);
        at_once(move |args| run(&services, args))
    };
    let each = |run: AsyncRun| {
        let services = Arc::clone(services);
        action(move |args, cancel, _| run(Arc::clone(&services), args, cancel))
    };
    let starting = Arc::clone(services);
    vec![
        (START_ACTION, action(move |args, _, _| start(Arc::clone(&starting), args))),
        (
            STOP_ACTION,
            with(|services, _| {
                mcp_host(services)?.stop();
                Ok(Json::Null)
            }),
        ),
        (
            NEW_TOKEN_ACTION,
            with(|services, _| mcp_host(services)?.new_token().map(|()| Json::Null).map_err(Thrown::message)),
        ),
        (COPY_ACTION, with(copy_configuration)),
        (MCP_ACTIONS.connect, each(|services, args, cancel| Box::pin(connect(services, args, cancel)))),
        (MCP_ACTIONS.undo_history, with(|services, args| Ok(undo_history(services, args)))),
        (MCP_ACTIONS.undo_write, with(undo_write)),
        (MCP_ACTIONS.open_tab, each(|services, args, cancel| Box::pin(open_tab(services, args, cancel)))),
        (ADVISOR_ACTION, each(|services, args, cancel| Box::pin(analyze(services, args, cancel)))),
        (SHARDING_ACTION, each(|services, args, cancel| Box::pin(sharding(services, args, cancel)))),
    ]
}
