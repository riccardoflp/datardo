//! An object used as a record (`Readonly<Record<string, T>>`), with its keys in the order JavaScript gives them, so
//! that the state the core holds writes the same JSON as the state TypeScript holds, and the window's mirror lists
//! the same keys in the same order.
//!
//! JavaScript keeps the keys of an object in the order they were added, except the keys that are array indexes
//! (`"0"`, `"7"`, up to 2³² − 2), which come first, in ascending order. Setting a key that is there keeps its place
//! (`{ ...record, [key]: value }`); a key removed and added again goes to the end.

use serde::de::{MapAccess, Visitor};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::marker::PhantomData;

/// An object of values by their keys, in JavaScript's order.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Record<T> {
    entries: Vec<(String, T)>,
}

impl<T> Default for Record<T> {
    fn default() -> Self {
        Self { entries: Vec::new() }
    }
}

/// The index a key is when it is an array index (`"0"`, `"12"`, not `"012"` nor `"-1"`), which JavaScript lists
/// before the other keys.
fn array_index(key: &str) -> Option<u32> {
    let bytes = key.as_bytes();
    let first = *bytes.first()?;
    if !bytes.iter().all(u8::is_ascii_digit) || (first == b'0' && bytes.len() > 1) || bytes.len() > 10 {
        return None;
    }
    key.parse::<u64>().ok().filter(|index| *index < 4_294_967_295).and_then(|index| u32::try_from(index).ok())
}

impl<T> Record<T> {
    /// An empty record: `{}`.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// The value of a key.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&T> {
        self.entries.iter().find(|(each, _)| each == key).map(|(_, value)| value)
    }

    /// The value of a key, to change it.
    pub fn get_mut(&mut self, key: &str) -> Option<&mut T> {
        self.entries.iter_mut().find(|(each, _)| each == key).map(|(_, value)| value)
    }

    /// Whether the key is there.
    #[must_use]
    pub fn contains_key(&self, key: &str) -> bool {
        self.entries.iter().any(|(each, _)| each == key)
    }

    /// Sets a key, as `record[key] = value` does: in its place when it is there, at the end otherwise (an array index
    /// among the others, in ascending order, before the other keys).
    pub fn insert(&mut self, key: impl Into<String>, value: T) {
        let key = key.into();
        if let Some(found) = self.get_mut(&key) {
            *found = value;
            return;
        }
        let at = match array_index(&key) {
            Some(index) => self
                .entries
                .iter()
                .position(|(each, _)| array_index(each).is_none_or(|other| other > index))
                .unwrap_or(self.entries.len()),
            None => self.entries.len(),
        };
        self.entries.insert(at, (key, value));
    }

    /// The record with a key set, as `{ ...record, [key]: value }` gives it.
    #[must_use]
    pub fn with(mut self, key: impl Into<String>, value: T) -> Self {
        self.insert(key, value);
        self
    }

    /// Removes a key, and gives its value.
    pub fn remove(&mut self, key: &str) -> Option<T> {
        let at = self.entries.iter().position(|(each, _)| each == key)?;
        Some(self.entries.remove(at).1)
    }

    /// The record without a key, as `const { [key]: _, ...rest } = record` gives it.
    #[must_use]
    pub fn without(mut self, key: &str) -> Self {
        self.remove(key);
        self
    }

    /// Keeps the entries for which `keep` is true, in their order.
    pub fn retain(&mut self, mut keep: impl FnMut(&str, &T) -> bool) {
        self.entries.retain(|(key, value)| keep(key, value));
    }

    /// Changes the value of a key in its place: `change` gives the new value, or `None` to remove the key. Nothing
    /// happens when the key is not there. Says whether it was.
    pub fn change(&mut self, key: &str, change: impl FnOnce(T) -> Option<T>) -> bool {
        let Some(at) = self.entries.iter().position(|(each, _)| each == key) else {
            return false;
        };
        let (key, value) = self.entries.remove(at);
        if let Some(value) = change(value) {
            self.entries.insert(at, (key, value));
        }
        true
    }

    /// The entries, in order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &T)> {
        self.entries.iter().map(|(key, value)| (key.as_str(), value))
    }

    /// The values, to change them, in order.
    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut T> {
        self.entries.iter_mut().map(|(_, value)| value)
    }

    /// The keys, in order.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|(key, _)| key.as_str())
    }

    /// The values, in order.
    pub fn values(&self) -> impl Iterator<Item = &T> {
        self.entries.iter().map(|(_, value)| value)
    }

    /// How many keys.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether there is no key.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl<T, K: Into<String>> FromIterator<(K, T)> for Record<T> {
    fn from_iter<I: IntoIterator<Item = (K, T)>>(entries: I) -> Self {
        let mut record = Self::new();
        for (key, value) in entries {
            record.insert(key, value);
        }
        record
    }
}

impl<T> IntoIterator for Record<T> {
    type Item = (String, T);
    type IntoIter = std::vec::IntoIter<(String, T)>;

    fn into_iter(self) -> Self::IntoIter {
        self.entries.into_iter()
    }
}

impl<T: Serialize> Serialize for Record<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.entries.len()))?;
        for (key, value) in &self.entries {
            map.serialize_entry(key, value)?;
        }
        map.end()
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Record<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(RecordVisitor(PhantomData))
    }
}

struct RecordVisitor<T>(PhantomData<T>);

impl<'de, T: Deserialize<'de>> Visitor<'de> for RecordVisitor<T> {
    type Value = Record<T>;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Record<T>, A::Error> {
        let mut record = Record::new();
        while let Some((key, value)) = map.next_entry::<String, T>()? {
            record.insert(key, value);
        }
        Ok(record)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_order_keys_were_added_in_and_a_key_set_again_keeps_its_place() {
        let record = Record::new().with("b", 1).with("a", 2).with("b", 3);
        assert_eq!(record.keys().collect::<Vec<_>>(), ["b", "a"]);
        assert_eq!(record.get("b"), Some(&3));
    }

    #[test]
    fn a_key_removed_and_added_again_goes_to_the_end() {
        let record = Record::new().with("b", 1).with("a", 2).without("b").with("b", 3);
        assert_eq!(record.keys().collect::<Vec<_>>(), ["a", "b"]);
    }

    #[test]
    fn array_indexes_come_first_in_ascending_order_as_in_javascript() {
        let record = Record::new().with("x", 0).with("10", 1).with("2", 2).with("01", 3).with("-1", 4);
        assert_eq!(record.keys().collect::<Vec<_>>(), ["2", "10", "x", "01", "-1"]);
        let json = serde_json::to_string(&record).unwrap_or_default();
        assert_eq!(json, r#"{"2":2,"10":1,"x":0,"01":3,"-1":4}"#);
    }

    #[test]
    fn reads_and_writes_the_keys_in_their_order() {
        let text = r#"{"z":1,"a":2,"m":3}"#;
        let record: Record<u32> = serde_json::from_str(text).unwrap_or_default();
        assert_eq!(serde_json::to_string(&record).unwrap_or_default(), text);
    }
}
