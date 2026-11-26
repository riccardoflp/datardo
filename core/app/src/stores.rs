//! The stored files the core keeps open (data.md, "How it is written"): each [`Kept`] store behind a lock, written a
//! moment after its last change by [`Stores::tick`], which the application calls from a timer, and at quit by
//! [`Stores::flush`]. TypeScript's `Store` did the same with a `setTimeout` per file.
//!
//! A write that fails is said once, by the store's own words, and tried again at the next tick; the next write that
//! succeeds lets it be said again.

use datardo_storage::{Found, Store, StoredFile};
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How often the stores are asked whether a change waits to be written.
pub const TICK: Duration = Duration::from_millis(100);

/// What says that a store could not be written: a notification, or a line of the Log.
pub type WriteFailed = Box<dyn Fn(&io::Error) + Send + Sync>;

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Something the stores write: a stored file, the secret storage.
pub trait Flushable: Send + Sync {
    /// Writes what waits when its delay has passed.
    ///
    /// # Errors
    /// When it cannot be written.
    fn write_if_due(&self, now: Instant) -> io::Result<()>;

    /// Writes what waits now: at quit.
    ///
    /// # Errors
    /// When it cannot be written.
    fn flush(&self) -> io::Result<()>;

    /// Says that it could not be written.
    fn failed(&self, error: &io::Error);
}

/// One stored file of the data folder, kept open.
pub struct Kept<K: StoredFile> {
    store: Mutex<Store<K>>,
    on_failure: WriteFailed,
}

impl<K: StoredFile + Send> Kept<K>
where
    K::Value: Send,
{
    /// Opens nothing yet: [`Kept::load`] reads the file.
    pub fn new(folder: &Path, kind: K, on_failure: WriteFailed) -> Self {
        Self { store: Mutex::new(Store::new(folder, kind)), on_failure }
    }

    /// Reads the file, as [`Store::load`].
    ///
    /// # Errors
    /// As [`Store::load`].
    pub fn load(&self) -> io::Result<Found> {
        lock(&self.store).load()
    }

    /// The content in memory.
    pub fn get(&self) -> K::Value {
        lock(&self.store).get().clone()
    }

    /// Reads the content in memory without copying it.
    pub fn read<R>(&self, read: impl FnOnce(&K::Value) -> R) -> R {
        read(lock(&self.store).get())
    }

    /// Changes the content, written a moment later; false for a file of a newer version, which is never written.
    pub fn set(&self, value: K::Value) -> bool {
        lock(&self.store).set(value)
    }

    /// Changes the content from what it is, under the lock; false for a file of a newer version.
    pub fn change(&self, change: impl FnOnce(&K::Value) -> K::Value) -> bool {
        let mut store = lock(&self.store);
        let changed = change(store.get());
        store.set(changed)
    }

    /// Whether changes can be saved.
    pub fn is_writable(&self) -> bool {
        lock(&self.store).is_writable()
    }
}

impl<K: StoredFile + Send> Flushable for Kept<K>
where
    K::Value: Send,
{
    fn write_if_due(&self, now: Instant) -> io::Result<()> {
        lock(&self.store).write_if_due(now).map(|_| ())
    }

    fn flush(&self) -> io::Result<()> {
        lock(&self.store).flush()
    }

    fn failed(&self, error: &io::Error) {
        (self.on_failure)(error);
    }
}

/// A store and whether its last write failed.
struct Watched {
    store: Arc<dyn Flushable>,
    failing: AtomicBool,
}

impl Watched {
    fn wrote(&self, written: io::Result<()>) {
        match written {
            Ok(()) => self.failing.store(false, Ordering::SeqCst),
            Err(error) => {
                if !self.failing.swap(true, Ordering::SeqCst) {
                    self.store.failed(&error);
                }
            }
        }
    }
}

/// Every store the core keeps open.
#[derive(Default)]
pub struct Stores {
    kept: Mutex<Vec<Arc<Watched>>>,
}

impl Stores {
    /// No store yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Writes this store from now on.
    pub fn add(&self, store: Arc<dyn Flushable>) {
        lock(&self.kept).push(Arc::new(Watched { store, failing: AtomicBool::new(false) }));
    }

    /// Stops writing this store: a store forgotten (the state file of a connection removed, whose file is deleted)
    /// is never written again, and goes once nothing else holds it.
    pub fn remove(&self, store: &Arc<dyn Flushable>) {
        lock(&self.kept).retain(|watched| !std::ptr::addr_eq(Arc::as_ptr(&watched.store), Arc::as_ptr(store)));
    }

    /// How many stores are written.
    #[must_use]
    pub fn len(&self) -> usize {
        lock(&self.kept).len()
    }

    /// Whether no store is written.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        lock(&self.kept).is_empty()
    }

    fn all(&self) -> Vec<Arc<Watched>> {
        lock(&self.kept).clone()
    }

    /// Writes the stores whose last change is old enough.
    pub fn tick(&self, now: Instant) {
        for watched in self.all() {
            watched.wrote(watched.store.write_if_due(now));
        }
    }

    /// Writes every store now: at quit.
    pub fn flush(&self) {
        for watched in self.all() {
            watched.wrote(watched.store.flush());
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use datardo_shared::json::{Json, JsonObject};
    use datardo_storage::Unreadable;
    use std::sync::atomic::AtomicUsize;

    #[derive(Clone, Copy)]
    struct Note;

    impl StoredFile for Note {
        type Value = String;
        fn path(&self) -> String {
            "note.json".to_owned()
        }
        fn holds(&self) -> &'static str {
            "The note"
        }
        fn version(&self) -> u64 {
            1
        }
        fn empty(&self) -> String {
            String::new()
        }
        fn read(&self, object: &JsonObject) -> Result<String, Unreadable> {
            Ok(object.get("text").and_then(Json::as_str).unwrap_or_default().to_owned())
        }
        fn write(&self, value: &String) -> JsonObject {
            let mut object = JsonObject::new();
            object.insert("text".to_owned(), Json::from(value.clone()));
            object
        }
    }

    mod the_stores {
        use super::*;

        #[test]
        fn write_a_change_once_its_delay_has_passed_and_everything_at_quit() {
            let folder = tempfile::tempdir().unwrap();
            let note = Arc::new(Kept::new(folder.path(), Note, Box::new(|_| {})));
            let stores = Stores::new();
            stores.add(Arc::clone(&note) as Arc<dyn Flushable>);
            assert!(note.set("one".to_owned()));
            stores.tick(Instant::now());
            assert!(!folder.path().join("note.json").exists());
            stores.tick(Instant::now() + Duration::from_secs(1));
            assert!(std::fs::read_to_string(folder.path().join("note.json")).unwrap().contains("\"one\""));
            assert!(note.change(|text| format!("{text} two")));
            stores.flush();
            assert!(std::fs::read_to_string(folder.path().join("note.json")).unwrap().contains("one two"));
        }

        #[test]
        fn never_write_a_store_removed_again() {
            let folder = tempfile::tempdir().unwrap();
            let note = Arc::new(Kept::new(folder.path(), Note, Box::new(|_| {})));
            let other = Arc::new(Kept::new(folder.path(), Note, Box::new(|_| {})));
            let stores = Stores::new();
            stores.add(Arc::clone(&note) as Arc<dyn Flushable>);
            stores.add(Arc::clone(&other) as Arc<dyn Flushable>);
            stores.remove(&(Arc::clone(&note) as Arc<dyn Flushable>));
            assert_eq!(stores.len(), 1);
            note.set("one".to_owned());
            drop(other);
            stores.flush();
            assert!(!folder.path().join("note.json").exists());
            assert_eq!(Arc::strong_count(&note), 1);
        }

        #[test]
        fn say_a_write_that_fails_once_until_one_succeeds() {
            let folder = tempfile::tempdir().unwrap();
            let blocked = folder.path().join("blocked");
            std::fs::write(&blocked, "a file where the folder should be").unwrap();
            let said = Arc::new(AtomicUsize::new(0));
            let counted = Arc::clone(&said);
            let note = Arc::new(Kept::new(
                &blocked,
                Note,
                Box::new(move |_| {
                    counted.fetch_add(1, Ordering::SeqCst);
                }),
            ));
            let stores = Stores::new();
            stores.add(Arc::clone(&note) as Arc<dyn Flushable>);
            note.set("one".to_owned());
            stores.flush();
            stores.flush();
            assert_eq!(said.load(Ordering::SeqCst), 1);
        }
    }
}
