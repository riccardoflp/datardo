//! The known hosts in the core (connection.trust-host-key): `known-hosts.json`, and the [`HostKeyCheck`] each SSH
//! tunnel is opened with. A key equal to the remembered one connects; another one is given to the feature, whose
//! question and confirmation open in the window when a person started the connection, and whose step is carried out
//! here. The check runs inside the plan that connects, so it does not queue a plan of its own. Ported from
//! `src/main/known-hosts.ts`.

use crate::services::Services;
use datardo_engines::{HostKeyCheck, TunnelTarget};
use datardo_features::connection::trust_host_key::{self, TRUSTED_ANSWER, server_key};
use datardo_runner::ports::Dialogs;
use datardo_runner::ports::StateHolder;
use datardo_runner::run::confirmation_of;
use datardo_shared::feature::{Answers, Context, Danger, Outcome, Plan, StartedBy, Step, first_answers};
use datardo_shared::ids::FeatureId;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::runner::LogKind;
use datardo_shared::target::Target;
use datardo_storage::known_hosts::with_host_key;
use std::sync::Arc;

const FEATURE: &str = "connection.trust-host-key";

/// `connection.remember-host-key` `{ server, fingerprint }`: writes the fingerprint of a server in the known hosts.
pub fn remember_host_key(services: &Services, server: &str, fingerprint: &str) {
    services.known_hosts.change(|known| with_host_key(known, server, fingerprint));
}

/// Carries out the plan the feature returned: the confirmation of a changed key, then the step.
async fn carry_out(services: &Services, context: &Context, plan: &Plan) -> bool {
    if plan.danger != Danger::None {
        let Ok(confirmation) = confirmation_of(plan, context) else { return false };
        if !services.dialogs.confirm(&FeatureId::from(FEATURE), confirmation).await {
            return false;
        }
    }
    for step in &plan.steps {
        if let Step::App(step) = step
            && step.action == "connection.remember-host-key"
        {
            let text = |name: &str| step.args.get(name).and_then(Json::as_str).unwrap_or_default().to_owned();
            remember_host_key(services, &text("server"), &text("fingerprint"));
            services.log(FEATURE, LogKind::Info, step.text.clone());
        }
    }
    true
}

/// Asks the feature what to do with a key that is not the remembered one, and does it.
async fn decide(services: &Services, started_by: StartedBy, args: Json) -> bool {
    let context = Context {
        feature: FeatureId::from(FEATURE),
        now: services.now(),
        platform: services.platform,
        started_by,
        place: None,
        target: Target::App,
        state: services.state.get(),
        zone: services.zone,
    };
    let mut answers: Answers = first_answers(args);
    for _ in 0..3 {
        match trust_host_key::plan(&context, &answers) {
            Ok(Outcome::Ask { question }) => {
                let Some(answered) = services.dialogs.ask(&FeatureId::from(FEATURE), question).await else {
                    return false;
                };
                answers.extend(answered);
                answers.insert(TRUSTED_ANSWER.to_owned(), Json::Bool(true));
            }
            Ok(Outcome::Run { plan }) => return !plan.steps.is_empty() && carry_out(services, &context, &plan).await,
            Ok(Outcome::Refuse { code, message }) => {
                services.log(FEATURE, LogKind::Refusal, format!("refused: {code} {message}"));
                return false;
            }
            Ok(Outcome::Read { .. }) | Err(_) => return false,
        }
    }
    false
}

/// The check of the host keys of a connection's tunnel: compares with the known hosts and, for a key not known, asks
/// when a person started the connection; a scheduled task, a tool of the MCP server or a reconnection does not ask.
#[must_use]
pub fn host_key_check(services: &Arc<Services>, started_by: StartedBy) -> HostKeyCheck {
    let services = Arc::downgrade(services);
    Arc::new(move |server: TunnelTarget, fingerprint: String| {
        let services = services.clone();
        Box::pin(async move {
            let Some(services) = services.upgrade() else { return false };
            let key = server_key(&server.host, f64::from(server.port));
            let remembered = services.known_hosts.read(|known| known.fingerprint(&key).map(str::to_owned));
            if remembered.as_deref() == Some(fingerprint.as_str()) {
                return true;
            }
            let mut args = JsonObject::new();
            args.insert("host".to_owned(), Json::from(server.host.clone()));
            args.insert("port".to_owned(), Json::from(server.port));
            args.insert("fingerprint".to_owned(), Json::from(fingerprint));
            if let Some(remembered) = remembered {
                args.insert("remembered".to_owned(), Json::from(remembered));
            }
            decide(&services, started_by, Json::Object(args)).await
        })
    })
}
