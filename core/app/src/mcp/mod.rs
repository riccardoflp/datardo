//! The MCP server's area in the core: the one [`McpHost`], made at start with the engines, the secret storage and the
//! app's state, and started or stopped by `mcp.server` each time `datardo.mcp.enabled` or `datardo.mcp.port` changes,
//! and once at start. The app actions the tools ask (`mcp.connect`, `mcp.undo-history`, `mcp.undo-write`,
//! `mcp.open-tab`, `saved-query.list`, `advisor.analyze`, `monitor.sharding`, `relation.detect`) are the core's own,
//! none of which writes to a deployment (`actions/mcp.rs`). Ported from `src/main/mcp/index.ts`.

pub mod advisor;
pub mod calls;
pub mod host;
pub mod http;
pub mod sharding;

use crate::actions::app_actions;
use crate::ports::EnginesPort;
use crate::secrets_kept::SecretsKept;
use crate::services::{Services, spawn};
use calls::CallPorts;
use datardo_features::mcp::read_data::mcp_settings;
use datardo_runner::ports::{AppAction, AppActions, StateHolder};
use datardo_shared::state::AppEvent;
use datardo_shared::state::settings::SettingsEvent;
use datardo_storage::Secret;
use host::{DEFAULT_RETRY, HostPorts, TokenStore};
use std::sync::{Arc, Weak};
use std::time::Duration;

pub use host::{ConfigurationForm, McpHost, TOKEN_KEY};

/// How long a Redis request of a tool is waited for (`mcp.output-limits`).
const REDIS_WAIT: Duration = Duration::from_secs(30);

/// The settings that start or stop the server again at once.
const FOLLOWED: [&str; 2] = ["datardo.mcp.enabled", "datardo.mcp.port"];

/// The secret storage of the core, for the token.
struct KeptTokens(Weak<Services>);

impl TokenStore for KeptTokens {
    fn get(&self, key: &str) -> Option<Secret> {
        self.0.upgrade().and_then(|services| services.secrets.get(key))
    }

    fn set(&self, key: &str, secret: Secret) -> Result<bool, String> {
        let services = self.0.upgrade().ok_or("Datardo is quitting.")?;
        let kept: &SecretsKept = &services.secrets;
        kept.set(key, secret).map_err(|error| error.to_string())
    }
}

/// The app actions of every area, as the runner carries them out: what a tool asks once the guard let it through.
struct CoreActions(Weak<Services>);

impl AppActions for CoreActions {
    fn get(&self, name: &str) -> Option<AppAction> {
        let services = self.0.upgrade()?;
        app_actions(&services).ok()?.get(name)
    }
}

/// The server, once the area has started.
///
/// # Errors
/// *Datardo's MCP server is not ready yet.* before.
pub fn mcp_host(services: &Services) -> Result<&Arc<McpHost>, datardo_runner::Thrown> {
    services.mcp.get().ok_or_else(|| datardo_runner::Thrown::message("Datardo's MCP server is not ready yet."))
}

/// Starts `mcp.server`, which listens or stops as the settings say.
fn follow(services: &Weak<Services>) {
    let services = services.clone();
    spawn(async move {
        if let Some(services) = services.upgrade() {
            services.start(Services::app_intent("mcp.server", None)).await;
        }
    });
}

/// Makes the server, starts it when the setting is on, and starts or stops it again when the settings change. Called
/// once the settings are loaded and the runner is made.
pub fn start(services: &Arc<Services>) {
    let weak = Arc::downgrade(services);
    let host = McpHost::new(HostPorts {
        secrets: Arc::new(KeptTokens(weak.clone())),
        random_bytes: Arc::new(datardo_storage::file_crypto::random),
        calls: CallPorts {
            state: Arc::clone(&services.state) as _,
            engines: Arc::new(EnginesPort(Arc::clone(&services.engines))),
            actions: Arc::new(CoreActions(weak.clone())),
            version: services.state.get().app.version.clone(),
            platform: services.platform,
            zone: services.zone,
            clock: Arc::clone(&services.clock),
            redis_wait: REDIS_WAIT,
        },
        retry: DEFAULT_RETRY,
    });
    let _ = services.mcp.set(Arc::clone(&host));
    let following = weak.clone();
    services.state.listen(Arc::new(move |event, _| {
        if let AppEvent::Settings(SettingsEvent::Changed { name, .. }) = event
            && FOLLOWED.contains(&name.as_str())
        {
            follow(&following);
        }
    }));
    services.on_quit(Box::new(move || host.stop()));
    if mcp_settings(&services.state.get().settings).enabled {
        follow(&weak);
    }
}
