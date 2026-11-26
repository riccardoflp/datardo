//! The stored files whose kinds the main process declared itself (data.md): `settings.json` (`src/main/settings.ts`),
//! `window.json` (`src/main/window-file.ts`) and `pins.json` (`src/main/nav.ts`), read and written as TypeScript did.

use datardo_features::window::placement::Placement;
use datardo_features::window::remember::placement_of;
use datardo_shared::json::{Json, JsonObject, to_json};
use datardo_shared::state::Record;
use datardo_shared::state::nav::{Pin, SavedQueryPlace};
use datardo_storage::{StoredFile, Unreadable};

/// `settings.json`, version 1: the settings the user changed, by full name, after its `version`. A name this version
/// does not declare is kept as it is.
#[derive(Clone, Copy, Debug, Default)]
pub struct SettingsFile;

impl StoredFile for SettingsFile {
    type Value = Record<Json>;

    fn path(&self) -> String {
        "settings.json".to_owned()
    }

    fn holds(&self) -> &'static str {
        "The settings"
    }

    fn version(&self) -> u64 {
        1
    }

    fn empty(&self) -> Record<Json> {
        Record::new()
    }

    fn read(&self, object: &JsonObject) -> Result<Record<Json>, Unreadable> {
        Ok(object.iter().filter(|(name, _)| name.as_str() != "version").map(|(k, v)| (k.clone(), v.clone())).collect())
    }

    fn write(&self, value: &Record<Json>) -> JsonObject {
        value.iter().map(|(name, value)| (name.to_owned(), value.clone())).collect()
    }
}

/// What `window.json` holds: the placement, when one was saved, and every other field as it was (the islands of
/// `nav.layout`).
#[derive(Clone, PartialEq, Debug, Default)]
pub struct WindowFileContent {
    /// The placement `window.remember` saved.
    pub placement: Option<Placement>,
    /// The other fields.
    pub others: JsonObject,
}

const PLACEMENT_FIELDS: [&str; 5] = ["left", "top", "width", "height", "maximized"];

/// `window.json`, version 1: the window's place, size and maximized state, and the fields it does not know.
#[derive(Clone, Copy, Debug, Default)]
pub struct WindowFile;

impl StoredFile for WindowFile {
    type Value = WindowFileContent;

    fn path(&self) -> String {
        "window.json".to_owned()
    }

    fn holds(&self) -> &'static str {
        "The window's size and place"
    }

    fn version(&self) -> u64 {
        1
    }

    fn empty(&self) -> WindowFileContent {
        WindowFileContent::default()
    }

    fn read(&self, object: &JsonObject) -> Result<WindowFileContent, Unreadable> {
        let others = object
            .iter()
            .filter(|(name, _)| name.as_str() != "version" && !PLACEMENT_FIELDS.contains(&name.as_str()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        Ok(WindowFileContent { placement: placement_of(&Json::Object(object.clone())), others })
    }

    fn write(&self, value: &WindowFileContent) -> JsonObject {
        let mut object = match value.placement.as_ref().map(to_json) {
            Some(Json::Object(placement)) => placement,
            _ => JsonObject::new(),
        };
        for (name, field) in &value.others {
            object.insert(name.clone(), field.clone());
        }
        object
    }
}

fn text<'a>(pin: &'a JsonObject, name: &str) -> Option<&'a str> {
    pin.get(name).and_then(Json::as_str)
}

fn whole(pin: &JsonObject, name: &str) -> Option<u32> {
    let number = pin.get(name)?.as_f64()?;
    (number.fract() == 0.0 && (0.0..=f64::from(u32::MAX)).contains(&number)).then(|| {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let whole = number as u32;
        whole
    })
}

fn is_hex(text: &str) -> bool {
    text.len().is_multiple_of(2) && text.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// A pin as stored, or `None` when it is not one (it is then left out, and the others are kept).
#[must_use]
pub fn read_pin(value: &Json) -> Option<Pin> {
    let pin = value.as_object()?;
    match text(pin, "kind")? {
        "collection" => Some(Pin::Collection {
            database: text(pin, "database")?.to_owned(),
            collection: text(pin, "collection")?.to_owned(),
            view: (pin.get("view") == Some(&Json::Bool(true))).then_some(true),
        }),
        "namespace" => {
            Some(Pin::Namespace { database: whole(pin, "database")?, namespace: text(pin, "namespace")?.to_owned() })
        }
        "key" => {
            let key_hex = text(pin, "keyHex").filter(|hex| is_hex(hex))?;
            Some(Pin::Key { database: whole(pin, "database")?, key_hex: key_hex.to_owned() })
        }
        "page" => Some(Pin::Page {
            page: text(pin, "page")?.to_owned(),
            title: text(pin, "title")?.to_owned(),
            database: text(pin, "database").map(str::to_owned),
        }),
        "saved-query" => Some(Pin::SavedQuery {
            database: text(pin, "database")?.to_owned(),
            collection: text(pin, "collection")?.to_owned(),
            name: text(pin, "name")?.to_owned(),
            place: match text(pin, "place") {
                Some("me") => Some(SavedQueryPlace::Me),
                Some("folder") => Some(SavedQueryPlace::Folder),
                _ => None,
            },
            file: text(pin, "file").map(str::to_owned),
            query: pin.get("query").filter(|query| query.is_object()).cloned(),
        }),
        _ => None,
    }
}

/// `pins.json`, version 1: `{ "connections": { "<connection id>": [pin, …] } }`.
#[derive(Clone, Copy, Debug, Default)]
pub struct PinsFile;

impl StoredFile for PinsFile {
    type Value = Record<Vec<Pin>>;

    fn path(&self) -> String {
        "pins.json".to_owned()
    }

    fn holds(&self) -> &'static str {
        "The pins"
    }

    fn version(&self) -> u64 {
        1
    }

    fn empty(&self) -> Record<Vec<Pin>> {
        Record::new()
    }

    fn read(&self, object: &JsonObject) -> Result<Record<Vec<Pin>>, Unreadable> {
        let Some(Json::Object(connections)) = object.get("connections") else {
            return Err(Unreadable::new("pins.json has no connections."));
        };
        Ok(connections
            .iter()
            .map(|(id, pins)| {
                let pins = pins.as_array().map(|pins| pins.iter().filter_map(read_pin).collect()).unwrap_or_default();
                (id.clone(), pins)
            })
            .collect())
    }

    fn write(&self, value: &Record<Vec<Pin>>) -> JsonObject {
        let mut ids: Vec<&str> = value.keys().filter(|id| value.get(id).is_some_and(|pins| !pins.is_empty())).collect();
        ids.sort_unstable();
        let connections: JsonObject =
            ids.into_iter().filter_map(|id| Some((id.to_owned(), to_json(value.get(id)?)))).collect();
        let mut object = JsonObject::new();
        object.insert("connections".to_owned(), Json::Object(connections));
        object
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use serde_json::json;

    fn object(value: Json) -> JsonObject {
        value.as_object().cloned().unwrap()
    }

    mod the_window_file {
        use super::*;

        #[test]
        fn keeps_the_fields_it_does_not_know_and_writes_the_placement_first() {
            let read = WindowFile
                .read(&object(json!({
                    "version": 1, "explorerWidth": 300, "left": 10, "top": 20, "width": 900, "height": 700,
                    "maximized": false
                })))
                .unwrap();
            assert_eq!(read.placement.map(|placement| placement.width), Some(900.0));
            assert_eq!(
                Json::Object(WindowFile.write(&read)),
                json!({ "left": 10, "top": 20, "width": 900, "height": 700, "maximized": false, "explorerWidth": 300 })
            );
        }
    }

    mod the_pins_file {
        use super::*;

        #[test]
        fn leaves_out_what_is_not_a_pin_and_writes_the_connections_in_order() {
            let read = PinsFile
                .read(&object(json!({ "version": 1, "connections": {
                    "c-2": [{ "kind": "collection", "database": "shop", "collection": "orders", "view": false }],
                    "c-1": [
                        { "kind": "key", "database": 0, "keyHex": "6b31" },
                        { "kind": "key", "database": 0, "keyHex": "zz" },
                        { "kind": "namespace", "database": 1.5, "namespace": "a" },
                        { "kind": "saved-query", "database": "d", "collection": "c", "name": "n", "place": "x" }
                    ],
                    "c-3": []
                } })))
                .unwrap();
            assert_eq!(
                Json::Object(PinsFile.write(&read)),
                json!({ "connections": {
                    "c-1": [
                        { "kind": "key", "database": 0, "keyHex": "6b31" },
                        { "kind": "saved-query", "database": "d", "collection": "c", "name": "n" }
                    ],
                    "c-2": [{ "kind": "collection", "database": "shop", "collection": "orders" }]
                } })
            );
            assert!(PinsFile.read(&object(json!({ "version": 1 }))).is_err());
        }
    }
}
