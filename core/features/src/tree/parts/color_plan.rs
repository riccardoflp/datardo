//! Ported from `src/features/tree/parts/color-plan.ts`
//! What `tree.set-collection-color` and `tree.set-database-color` share: what they were started on (the node of the
//! tree, or from Go to the active tab), and the plan of one app step that writes the entry of the map on the connection
//! (`tree.color-of`).

use crate::connection::color_presets::color_label;
use crate::tree::color_of::{ColorDatabase, ColorTarget, entry_of, own_color};
use crate::tree::text;
use crate::tree::types::is_object;
use datardo_shared::color::OwnColor;
use datardo_shared::connection::ConnectionView;
use datardo_shared::feature::{Answers, AppStep, Context, NO_DANGER, Outcome, Plan, Step, Undo, run};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, JsonObject};
use datardo_shared::state::connections::saved_connection;
use datardo_shared::state::tabs::{TabShows, active_tab_of, tab_connection_of};
use serde_json::json;

/// What the color is set on: the connection and the target.
#[derive(Clone, PartialEq, Debug)]
pub struct ColorPlace<'a> {
    /// The connection.
    pub connection: &'a ConnectionView,
    /// The target.
    pub target: ColorTarget,
}

/// The arguments a feature was started with: `answers.args` when it is an object, an empty object otherwise.
#[must_use]
pub fn arguments_of(answers: &Answers) -> JsonObject {
    match answers.get("args") {
        Some(args) if is_object(args) => args.as_object().cloned().unwrap_or_default(),
        _ => JsonObject::new(),
    }
}

fn connection_of<'a>(context: &'a Context, args: &JsonObject) -> Option<&'a ConnectionView> {
    let id = match args.get("connection") {
        Some(Json::String(given)) => ConnectionId::from(given.as_str()),
        _ => context.state.nav.current.clone()?,
    };
    saved_connection(&context.state.connections, &id)
}

/// A text argument that is not empty.
fn named(args: &JsonObject, name: &str) -> Option<String> {
    args.get(name).and_then(Json::as_str).filter(|text| !text.is_empty()).map(str::to_owned)
}

/// The target the node of the tree gave: `{ database, collection }`, `{ database, bucket }`, or `{ database }`.
fn target_of_args(args: &JsonObject) -> Option<ColorTarget> {
    let database = args.get("database")?;
    if database.is_number() {
        // A Redis database: its number, as the tree gives it.
        let number = database.as_u64().and_then(|number| u32::try_from(number).ok())?;
        return Some(ColorTarget::Database { database: ColorDatabase::Number(number) });
    }
    let database = database.as_str().filter(|text| !text.is_empty())?.to_owned();
    if let Some(collection) = named(args, "collection") {
        return Some(ColorTarget::Collection { database, collection });
    }
    Some(match named(args, "bucket") {
        Some(bucket) => ColorTarget::Bucket { database, bucket },
        None => ColorTarget::Database { database: ColorDatabase::Name(database) },
    })
}

/// The collection, view or bucket a tab was opened on: a collection tab, a document tab, the page of a bucket.
#[must_use]
pub fn collection_of_shows(shows: &TabShows) -> Option<ColorTarget> {
    match shows {
        TabShows::Collection { database, collection, .. } | TabShows::Document { database, collection, .. } => {
            Some(ColorTarget::Collection { database: database.clone(), collection: collection.clone() })
        }
        TabShows::Page { page, database, of, .. } => {
            let bucket = if page == "gridfs" { of.as_ref().and_then(|of| of.first()) } else { None };
            Some(ColorTarget::Bucket { database: database.clone()?, bucket: bucket?.clone() })
        }
        TabShows::App { .. }
        | TabShows::Keys { .. }
        | TabShows::Key { .. }
        | TabShows::Playground { .. }
        | TabShows::Console { .. } => None,
    }
}

/// The database a tab was opened on: that of a collection tab, a GridFS page, a keys or key tab, a page of one.
#[must_use]
pub fn database_of_shows(shows: &TabShows) -> Option<ColorTarget> {
    match shows {
        TabShows::Collection { database, .. } | TabShows::Document { database, .. } => {
            Some(ColorTarget::Database { database: ColorDatabase::Name(database.clone()) })
        }
        TabShows::Keys { database, .. } | TabShows::Key { database, .. } => {
            Some(ColorTarget::Database { database: ColorDatabase::Number(*database) })
        }
        TabShows::Page { database, .. } => {
            Some(ColorTarget::Database { database: ColorDatabase::Name(database.clone()?) })
        }
        TabShows::App { .. } | TabShows::Playground { .. } | TabShows::Console { .. } => None,
    }
}

/// What a color is set on: the node it was started on, or from Go to what the active tab shows.
#[must_use]
pub fn color_place_of<'a>(
    context: &'a Context,
    answers: &Answers,
    of_shows: fn(&TabShows) -> Option<ColorTarget>,
) -> Option<ColorPlace<'a>> {
    let args = arguments_of(answers);
    if let Some(given) = target_of_args(&args) {
        let connection = connection_of(context, &args)?;
        return Some(ColorPlace { connection, target: given });
    }
    let active = active_tab_of(&context.state.tabs)?;
    let target = of_shows(&active.shows)?;
    let connection = saved_connection(&context.state.connections, tab_connection_of(active)?)?;
    Some(ColorPlace { connection, target })
}

/// The name in the title of the list: `orders`, `fs`, `shop`, `db3`.
#[must_use]
pub fn name_of(target: &ColorTarget) -> String {
    match target {
        ColorTarget::Database { database: ColorDatabase::Number(number) } => format!("db{number}"),
        ColorTarget::Database { database: ColorDatabase::Name(name) } => name.clone(),
        ColorTarget::Collection { collection, .. } => collection.clone(),
        ColorTarget::Bucket { bucket, .. } => bucket.clone(),
    }
}

/// How a step names the target: `shop.orders`, `the GridFS bucket shop.fs`, `the database shop`, `db3`.
fn words_of(target: &ColorTarget) -> String {
    match target {
        ColorTarget::Database { database: ColorDatabase::Number(_) } => name_of(target),
        ColorTarget::Database { database: ColorDatabase::Name(name) } => text::colors::database(name),
        ColorTarget::Collection { database, collection } => format!("{database}.{collection}"),
        ColorTarget::Bucket { database, bucket } => text::colors::bucket(database, bucket),
    }
}

fn step_of(place: &ColorPlace<'_>, color: Option<&OwnColor>) -> AppStep {
    let entry = entry_of(&place.target);
    let words = words_of(&place.target);
    let name = &place.connection.saved.name;
    AppStep {
        text: match color {
            None => text::colors::remove(&words, name),
            Some(OwnColor::None) => text::colors::set(&words, name, "none"),
            Some(OwnColor::Color(color)) => text::colors::set(&words, name, &color_label(color).to_lowercase()),
        },
        on_failure: None,
        group: None,
        action: "tree.set-color".to_owned(),
        args: json!({ "connection": place.connection.saved.id, "map": entry.map, "key": entry.key, "color": color }),
    }
}

/// The plan of one app step that sets the own color of the target to a color or `none`, or removes it when `color` is
/// `None`; with nothing to do when the entry is already so.
#[must_use]
pub fn color_plan(place: &ColorPlace<'_>, color: Option<&OwnColor>) -> Outcome {
    let unchanged = own_color(place.connection, &place.target) == color;
    run(Plan {
        title: text::colors::title(&name_of(&place.target)),
        steps: if unchanged { Vec::new() } else { vec![Step::App(step_of(place, color))] },
        danger: NO_DANGER,
        touches: None,
        undo: Undo::Cannot { cannot: text::colors::CANNOT_UNDO.to_owned() },
        publishes: false,
        after: Vec::new(),
    })
}
