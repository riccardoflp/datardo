//! The app's state and the one function that changes it (architecture, "State"; R3.3). Ported part by part from
//! `src/shared/state`; until a part is ported, the state is held as JSON.

use serde::{Deserialize, Serialize};

/// Everything the window shows and the features decide from, apart from the results of reads.
#[derive(Clone, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct AppState(pub crate::json::Json);
