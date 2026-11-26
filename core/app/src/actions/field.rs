//! Ported from `src/main/actions/field.ts`
//!
//! The action of the field area the runner carries out for the second step of `field.rename` and `field.remove`
//! (`field.layout-follows`): the columns' layout of the collection follows the field, renamed to `to` or dropped
//! without it, in the app's state and in `state/<connection id>.json`, as `table.save-columns` remembers it.

use super::{at_once, fields};
use crate::services::Services;
use crate::table::save_columns;
use datardo_features::field::layout_follows::{ColumnsLayout, renamed_layout};
use datardo_runner::Thrown;
use datardo_runner::ports::{AppAction, StateHolder};
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::table::remembered_columns;
use std::sync::Arc;

/// A text field of the arguments, not empty.
fn field_of<'a>(args: &'a Json, name: &str) -> Option<&'a str> {
    fields(args).get(name).and_then(Json::as_str).filter(|value| !value.is_empty())
}

fn needed<'a>(args: &'a Json, name: &str) -> Result<&'a str, Thrown> {
    field_of(args, name).ok_or_else(|| Thrown::message(format!("The action needs {name}.")))
}

/// `table.rename-in-layout`: `{ connection, database, collection, from, to? }`.
fn rename_in_layout(services: &Arc<Services>, args: &Json) -> Result<(), Thrown> {
    let connection = needed(args, "connection")?;
    let database = needed(args, "database")?;
    let collection = needed(args, "collection")?;
    let from = needed(args, "from")?;
    let to = field_of(args, "to");
    let before = remembered_columns(&services.state.get().table, connection, database, collection);
    let mut layout: ColumnsLayout = serde_json::to_value(&before.layout)
        .and_then(serde_json::from_value)
        .map_err(|error| Thrown::message(error.to_string()))?;
    layout.expanded = Some(before.expanded);
    let mut after = renamed_layout(&layout, from, to);
    let expanded = after.expanded.take().unwrap_or_default();
    let layout = match serde_json::to_value(&after) {
        Ok(Json::Object(object)) => object,
        _ => JsonObject::new(),
    };
    let mut saved = JsonObject::new();
    saved.insert("connection".to_owned(), Json::from(connection));
    saved.insert("database".to_owned(), Json::from(database));
    saved.insert("collection".to_owned(), Json::from(collection));
    saved.insert("layout".to_owned(), Json::Object(layout));
    saved.insert("expanded".to_owned(), Json::from(expanded));
    save_columns(services, &Json::Object(saved))
}

/// The actions of this area, by name.
pub fn actions(services: &Arc<Services>) -> Vec<(&'static str, AppAction)> {
    let renaming = Arc::clone(services);
    vec![("table.rename-in-layout", at_once(move |args| rename_in_layout(&renaming, args).map(|()| Json::Null)))]
}
