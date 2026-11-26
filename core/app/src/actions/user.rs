//! Ported from `src/main/actions/user.ts`
//!
//! The action of the user area the runner carries out for **Save in the connection** of `user.change-password` (D49):
//! the new password of the user a connection signs in as goes into that connection's secrets, in the secret storage
//! only (R14.1), so that the next connect signs in with it. The client that is open stays as it is: the connection
//! stays connected. Nothing of the password goes back to the window: the state is told which secrets are saved.

use super::{at_once, text};
use crate::connections::{
    dispatch, find_connection, full_connection_string, option_secrets, view_of, write_given_secrets,
};
use crate::services::Services;
use datardo_features::user::change_password::{SAVE_PASSWORD_ACTION, connection_string_with_password};
use datardo_runner::Thrown;
use datardo_runner::ports::AppAction;
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::Json;
use datardo_shared::state::connections::ConnectionsEvent;
use std::sync::Arc;

/// `connection.save-password` `{ connection, password }`: the connection's password replaced by the one given.
fn save_password(services: &Services, args: &Json) -> Result<Json, Thrown> {
    let id = text(args, "connection").map(ConnectionId::from);
    let password = text(args, "password").filter(|password| !password.is_empty());
    let connection = id.as_ref().and_then(|id| find_connection(services, id));
    let (Some(id), Some(connection), Some(password)) = (id, connection, password) else {
        return Err(Thrown::message("The action needs a saved connection and a password."));
    };
    let Some(saved) = full_connection_string(services, &id) else {
        return Err(Thrown::message(format!("The connection {} has no connection string saved.", connection.name)));
    };
    let options = option_secrets(services, &id);
    write_given_secrets(services, &id, connection_string_with_password(saved.expose(), password), &options)?;
    dispatch(services, ConnectionsEvent::Saved { connection: Box::new(view_of(services, &connection)) });
    Ok(Json::Null)
}

/// The actions of this area, by name.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    let kept = Arc::clone(services);
    vec![(SAVE_PASSWORD_ACTION, at_once(move |args| save_password(&kept, args)))]
}
