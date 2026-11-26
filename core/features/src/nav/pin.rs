//! Ported from `src/features/nav/pin.ts`
//! Feature: nav.pin. Pins, unpins and reorders the collections, namespaces, keys, pages and saved queries used most, at
//! the top of the tree island, for each connection. Pins are Datardo's own data (`pins.json`): nothing is read from a
//! deployment.

use super::text::pin as text;
use super::types::{NavInput, app_plan, app_step, find_connection, nav_input, start_args};
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, refuse, run};
use datardo_shared::ids::ConnectionId;
use datardo_shared::js::js_number_text;
use datardo_shared::json::{Json, js_number};
use datardo_shared::state::nav::{Pin, SavedQueryPlace};
use datardo_shared::state::tabs::TabShows;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// How many pins a connection can have (Datardo's choice).
pub const PIN_LIMIT: usize = 50;

/// The pin of what a tab shows, when it can be pinned: a database, a document, a console, a playground cannot.
#[must_use]
pub fn pin_of_tab(tab: &TabShows) -> Option<Pin> {
    match tab {
        TabShows::Collection { database, collection, view, .. } => Some(Pin::Collection {
            database: database.clone(),
            collection: collection.clone(),
            view: (*view == Some(true)).then_some(true),
        }),
        TabShows::Keys { database, namespace, .. } => {
            namespace.as_ref().map(|namespace| Pin::Namespace { database: *database, namespace: namespace.clone() })
        }
        TabShows::Key { database, key, .. } => Some(Pin::Key { database: *database, key_hex: hex_of_text(key) }),
        TabShows::Page { page, title, database, .. } => {
            Some(Pin::Page { page: page.clone(), title: title.clone(), database: database.clone() })
        }
        TabShows::App { .. } | TabShows::Document { .. } | TabShows::Playground { .. } | TabShows::Console { .. } => {
            None
        }
    }
}

/// The hexadecimal of the UTF-8 bytes of a text, as a pinned key keeps its name.
#[must_use]
pub fn hex_of_text(name: &str) -> String {
    name.bytes().map(|byte| format!("{byte:02x}")).collect()
}

/// `Number.parseInt(pair, 16)` as a byte of a `Uint8Array`: the leading hexadecimal digits, `0` when there are none.
fn byte_of_pair(pair: &[char]) -> u8 {
    let mut value: u32 = 0;
    for character in pair {
        match character.to_digit(16) {
            Some(digit) => value = value * 16 + digit,
            None => break,
        }
    }
    u8::try_from(value).unwrap_or(0)
}

/// The text of a key's name from the hexadecimal of its bytes; bytes that are not UTF-8 show as `\xNN`.
#[must_use]
pub fn text_of_hex(hex: &str) -> String {
    let characters: Vec<char> = hex.chars().collect();
    let bytes: Vec<u8> = characters.as_chunks::<2>().0.iter().map(|pair| byte_of_pair(pair)).collect();
    match String::from_utf8(bytes) {
        Ok(text) => text,
        // A name that is not UTF-8 is shown byte by byte, as value.format does for bytes; nothing is lost from the pin.
        Err(error) => error.as_bytes().iter().map(|byte| format!("\\x{byte:02x}")).collect(),
    }
}

/// Whether two pins are the same thing.
#[must_use]
pub fn is_same_pin(one: &Pin, other: &Pin) -> bool {
    pin_key(one) == pin_key(other)
}

fn pin_key(pin: &Pin) -> String {
    match pin {
        Pin::Collection { database, collection, .. } => format!("collection {database}.{collection}"),
        Pin::Namespace { database, namespace } => format!("namespace {database} {namespace}"),
        Pin::Key { database, key_hex } => format!("key {database} {key_hex}"),
        Pin::Page { page, database, .. } => format!("page {} {page}", database.as_deref().unwrap_or("")),
        // One in the folder is its file, which another file of the same name is not; one for me is its name.
        Pin::SavedQuery { database, collection, name, place, file, .. } => match (place, file) {
            (Some(SavedQueryPlace::Folder), Some(file)) => format!("saved-query file {file}"),
            _ => format!("saved-query {database}.{collection} {name}"),
        },
    }
}

/// How a step names a pin: `shop.orders`, `orders:2026: in db0`, `Monitor`.
#[must_use]
pub fn pin_text(pin: &Pin) -> String {
    match pin {
        Pin::Collection { database, collection, .. } => format!("{database}.{collection}"),
        Pin::Namespace { database, namespace } => format!("{namespace} in db{database}"),
        Pin::Key { database, key_hex } => format!("{} in db{database}", text_of_hex(key_hex)),
        Pin::Page { title, database, .. } => match database {
            None => title.clone(),
            Some(database) => format!("{database} / {title}"),
        },
        Pin::SavedQuery { database, collection, name, .. } => format!("{name} of {database}.{collection}"),
    }
}

/// A pin as the Pinned section shows it: its name, and the rest of its path, dimmed, when two have the same name.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct PinLabel {
    /// Its name.
    pub name: String,
    /// The rest of its path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rest: Option<String>,
}

fn name_and_rest(pin: &Pin) -> (String, String) {
    match pin {
        Pin::Collection { database, collection, .. } => (collection.clone(), database.clone()),
        Pin::Namespace { database, namespace } => (namespace.clone(), format!("db{database}")),
        Pin::Key { database, key_hex } => (text_of_hex(key_hex), format!("db{database}")),
        Pin::Page { title, database, .. } => (title.clone(), database.clone().unwrap_or_default()),
        Pin::SavedQuery { database, collection, name, .. } => (name.clone(), format!("{database}.{collection}")),
    }
}

/// The labels of the pins of a connection, in their order.
#[must_use]
pub fn pin_labels(pins: &[Pin]) -> Vec<PinLabel> {
    let parts: Vec<(String, String)> = pins.iter().map(name_and_rest).collect();
    parts
        .iter()
        .map(|(name, rest)| {
            let twins = parts.iter().filter(|(other, _)| other == name).count();
            PinLabel { name: name.clone(), rest: (twins > 1 && !rest.is_empty()).then(|| rest.clone()) }
        })
        .collect()
}

/// The pins with one more at the end; the same when it is pinned already.
#[must_use]
pub fn with_pin(pins: &[Pin], pin: &Pin) -> Vec<Pin> {
    let mut pins = pins.to_vec();
    if !pins.iter().any(|each| is_same_pin(each, pin)) {
        pins.push(pin.clone());
    }
    pins
}

/// The pins without one.
#[must_use]
pub fn without_pin(pins: &[Pin], pin: &Pin) -> Vec<Pin> {
    pins.iter().filter(|each| !is_same_pin(each, pin)).cloned().collect()
}

/// The pins with one moved, or `None` when they stay the same: the pin is not there, or the place is outside the list
/// or where it is.
fn moved(pins: &[Pin], pin: &Pin, to: f64) -> Option<Vec<Pin>> {
    let from = pins.iter().position(|each| is_same_pin(each, pin))?;
    #[allow(clippy::cast_precision_loss)]
    let (length, from_number) = (pins.len() as f64, from as f64);
    if to < 0.0 || to >= length || to == from_number {
        return None;
    }
    // `slice` cuts a place that is not whole down to the whole number under it.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let to = to.trunc() as usize;
    let mut rest: Vec<Pin> =
        pins.iter().enumerate().filter(|(index, _)| *index != from).map(|(_, each)| each.clone()).collect();
    rest.insert(to.min(rest.len()), pins[from].clone());
    Some(rest)
}

/// The pins with one moved to a place, counted from 0; the same when the place is outside the list.
#[must_use]
pub fn with_pin_moved(pins: &[Pin], pin: &Pin, to: f64) -> Vec<Pin> {
    moved(pins, pin, to).unwrap_or_else(|| pins.to_vec())
}

/// What to do with a pin.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PinAction {
    Pin,
    Unpin,
    Move,
}

/// What a pin's arguments say: which pin, on which connection, and what to do with it.
struct PinArgs {
    action: PinAction,
    connection: String,
    pin: Pin,
    /// The pin as it was given, which the step carries.
    given: Json,
    to: f64,
}

fn pin_args(answers: &Answers) -> Option<PinArgs> {
    let args = start_args(answers);
    let given = args.get("pin").filter(|pin| pin.is_object())?.clone();
    let connection = args.get("connection").and_then(Json::as_str)?.to_owned();
    let pin: Pin = serde_json::from_value(given.clone()).ok()?;
    let action = match args.get("action").and_then(Json::as_str) {
        Some("unpin") => PinAction::Unpin,
        Some("move") => PinAction::Move,
        _ => PinAction::Pin,
    };
    Some(PinArgs { action, connection, pin, given, to: args.get("to").and_then(Json::as_f64).unwrap_or(0.0) })
}

/// The plan for the nav input given.
#[must_use]
pub fn plan_for(input: &NavInput, answers: &Answers) -> Outcome {
    let Some(args) = pin_args(answers) else {
        return run(app_plan("Pin", Vec::new(), Vec::new()));
    };
    let id = ConnectionId::from(args.connection.as_str());
    let name =
        find_connection(&input.connections, Some(&id)).map_or(args.connection.as_str(), |found| found.name.as_str());
    let pins: &[Pin] = input.nav.pins.get(&args.connection).map_or(&[], Vec::as_slice);
    let what = pin_text(&args.pin);
    let changed = json!({ "connection": args.connection, "pin": args.given });
    match args.action {
        PinAction::Pin => {
            if pins.iter().any(|each| is_same_pin(each, &args.pin)) {
                return run(app_plan(&format!("Pin {what}"), Vec::new(), Vec::new()));
            }
            if pins.len() >= PIN_LIMIT {
                #[allow(clippy::cast_precision_loss)]
                return refuse("nav.pin/too-many", text::too_many(name, PIN_LIMIT as f64));
            }
            let step = app_step(&format!("pin {what} on {name}"), "nav.add-pin", changed);
            run(app_plan(&format!("Pin {what}"), vec![step], Vec::new()))
        }
        PinAction::Unpin => {
            let step = app_step(&format!("unpin {what} on {name}"), "nav.remove-pin", changed);
            run(app_plan(&format!("Unpin {what}"), vec![step], Vec::new()))
        }
        PinAction::Move => {
            if moved(pins, &args.pin, args.to).is_none() {
                return run(app_plan(&format!("Move {what}"), Vec::new(), Vec::new()));
            }
            let words = format!("move {what} to place {} of the pins of {name}", js_number_text(args.to + 1.0));
            let mut changed = changed;
            if let Json::Object(fields) = &mut changed {
                fields.insert("to".to_owned(), js_number(args.to));
            }
            run(app_plan(&format!("Move {what}"), vec![app_step(&words, "nav.move-pin", changed)], Vec::new()))
        }
    }
}

/// Pins, unpins or moves a pin: `args` is `{ action: 'pin' | 'unpin' | 'move', connection, pin, to? }`, `to` the place
/// counted from 0.
///
/// # Errors
/// Never: the TypeScript throws nothing.
pub fn plan(context: &Context, answers: &Answers) -> Decided<Outcome> {
    Ok(plan_for(&nav_input(&context.state), answers))
}

/// The feature, as the runner starts it.
pub const PIN: OperationFeature = OperationFeature { id: "nav.pin", plan };

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    mod nav_pin {
        use super::super::*;
        use crate::nav::testing::{cache_local, input, keys_of, local, nav_with, orders_tab, outcome_json};
        use datardo_shared::feature::first_answers;
        use datardo_shared::state::Record;
        use datardo_shared::state::nav::NavState;

        fn collection(database: &str, collection: &str) -> Pin {
            Pin::Collection { database: database.to_owned(), collection: collection.to_owned(), view: None }
        }

        fn orders() -> Pin {
            collection("shop", "orders")
        }

        fn users() -> Pin {
            collection("shop", "users")
        }

        fn monitor() -> Pin {
            Pin::Page { page: "monitor".to_owned(), title: "Monitor".to_owned(), database: None }
        }

        fn with_pins(pins: Vec<Pin>) -> NavInput {
            let mut record = Record::new();
            record.insert("local", pins);
            NavInput {
                connections: vec![local(), cache_local()],
                nav: NavState { pins: record, ..nav_with() },
                ..input()
            }
        }

        fn args(value: Json) -> Answers {
            first_answers(value)
        }

        #[test]
        fn pin_on_the_collection_tab_of_shop_orders_of_local_adds_orders_at_the_end_of_the_pins_of_local() {
            let nav = NavInput { active_tab: orders_tab(), ..with_pins(vec![users()]) };
            let outcome = outcome_json(&plan_for(
                &nav,
                &args(json!({ "action": "pin", "connection": "local", "pin": orders() })),
            ));
            assert_eq!(outcome["kind"], "run");
            assert_eq!(outcome["plan"]["steps"][0]["text"], "pin shop.orders on Local");
            assert_eq!(outcome["plan"]["steps"][0]["action"], "nav.add-pin");
            assert_eq!(with_pin(&[users()], &orders()), vec![users(), orders()]);
        }

        /// The TypeScript reads the scope bar, which the window draws (D76); here, the pin it offers.
        #[test]
        fn the_scope_bar_reads_unpin_once_it_is_pinned_pin_before() {
            let pin = pin_of_tab(&orders_tab().shows).unwrap();
            assert!(!with_pins(Vec::new()).nav.pins.get("local").unwrap().iter().any(|each| is_same_pin(each, &pin)));
            assert!(
                with_pins(vec![orders()]).nav.pins.get("local").unwrap().iter().any(|each| is_same_pin(each, &pin))
            );
        }

        #[test]
        fn keeps_the_pins_of_each_connection_apart() {
            let mut pins = Record::new();
            pins.insert("local", vec![orders()]);
            pins.insert("cache-local", vec![Pin::Namespace { database: 0, namespace: "orders:".to_owned() }]);
            let nav = NavInput {
                connections: vec![local(), cache_local()],
                active_tab: crate::nav::types::ActiveTab::of(keys_of(&cache_local(), 0, None)),
                nav: NavState { pins, ..nav_with() },
                ..input()
            };
            let of_cache = nav.nav.pins.get(cache_local().id.as_str()).unwrap();
            assert_eq!(of_cache.len(), 1);
            assert!(matches!(&of_cache[0], Pin::Namespace { namespace, .. } if namespace == "orders:"));
        }

        #[test]
        fn with_shop_orders_and_crm_orders_both_pinned_the_two_read_orders_shop_and_orders_crm() {
            let label =
                |name: &str, rest: Option<&str>| PinLabel { name: name.to_owned(), rest: rest.map(str::to_owned) };
            assert_eq!(
                pin_labels(&[orders(), collection("crm", "orders"), users()]),
                vec![label("orders", Some("shop")), label("orders", Some("crm")), label("users", None)]
            );
        }

        #[test]
        fn moving_the_third_pin_above_the_first_makes_it_the_first() {
            assert_eq!(
                with_pin_moved(&[orders(), users(), monitor()], &monitor(), 0.0),
                vec![monitor(), orders(), users()]
            );
            let nav = with_pins(vec![orders(), users(), monitor()]);
            let outcome = outcome_json(&plan_for(
                &nav,
                &args(json!({ "action": "move", "connection": "local", "pin": monitor(), "to": 0 })),
            ));
            assert_eq!(outcome["plan"]["steps"][0]["text"], "move Monitor to place 1 of the pins of Local");
            assert_eq!(outcome["plan"]["steps"][0]["args"]["to"], json!(0));
        }

        #[test]
        fn alt_up_on_the_first_pin_changes_nothing() {
            assert_eq!(with_pin_moved(&[orders(), users()], &orders(), -1.0), vec![orders(), users()]);
            let nav = with_pins(vec![orders(), users()]);
            let outcome = outcome_json(&plan_for(
                &nav,
                &args(json!({ "action": "move", "connection": "local", "pin": orders(), "to": -1 })),
            ));
            assert_eq!(outcome["kind"], "run");
            assert_eq!(outcome["plan"]["steps"], json!([]));
        }

        #[test]
        fn unpin_on_the_last_pin_leaves_no_pin_so_the_pinned_section_is_not_shown() {
            assert_eq!(without_pin(&[orders()], &orders()), Vec::<Pin>::new());
            let outcome = outcome_json(&plan_for(
                &with_pins(vec![orders()]),
                &args(json!({ "action": "unpin", "connection": "local", "pin": orders() })),
            ));
            assert_eq!(outcome["plan"]["steps"][0]["text"], "unpin shop.orders on Local");
            assert_eq!(outcome["plan"]["steps"][0]["action"], "nav.remove-pin");
        }

        #[test]
        fn a_read_only_connection_can_pin_and_unpin() {
            let read_only = crate::nav::types::SavedConnection { read_only: true, ..local() };
            let nav = NavInput { connections: vec![read_only], ..input() };
            let outcome = plan_for(&nav, &args(json!({ "action": "pin", "connection": "local", "pin": orders() })));
            assert!(matches!(outcome, Outcome::Run { .. }));
        }

        #[test]
        fn refuses_the_51st_pin_of_local() {
            let fifty: Vec<Pin> = (0..50).map(|index| collection("shop", &format!("c{index}"))).collect();
            let outcome =
                plan_for(&with_pins(fifty), &args(json!({ "action": "pin", "connection": "local", "pin": orders() })));
            assert_eq!(outcome, refuse("nav.pin/too-many", "Local already has 50 pinned items. Unpin one first."));
        }

        /// The TypeScript also reads the scope bar, which the window draws (D76).
        #[test]
        fn is_not_offered_on_a_database_on_a_document_tab_or_on_home() {
            let document = TabShows::Document {
                connection: local().id,
                database: "shop".to_owned(),
                collection: "orders".to_owned(),
                id: "65f1…a2c".to_owned(),
                id_json: None,
                new_document: None,
                view: None,
            };
            assert_eq!(pin_of_tab(&keys_of(&cache_local(), 0, None)), None);
            assert_eq!(pin_of_tab(&document), None);
            assert_eq!(pin_of_tab(&input().active_tab.shows), None);
        }

        #[test]
        fn keeps_the_bytes_of_a_pinned_key_whose_name_is_not_text() {
            assert_eq!(text_of_hex(&hex_of_text("orders:2026:42")), "orders:2026:42");
            assert_eq!(text_of_hex("ff00"), "\\xff\\x00");
        }
    }
}
