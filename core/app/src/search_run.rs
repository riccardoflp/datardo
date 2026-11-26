//! Ported from `src/main/search-run.ts`
//!
//! One search of the Search documents page carried out against MongoDB (`search.collections`, then `search.scan`): the
//! collections of the scope listed, then read from their first document through cursors kept by the engine, three
//! collections at a time, in batches of 500, without a time limit; each batch goes through `search.match`. The news
//! reaches whoever follows the search at most every 200 ms. Stopping (the token) closes every open cursor at once and
//! keeps what was found; nothing that arrives after changes the search.

use datardo_features::search::collections::{CollectionsRead, first_request, next_requests, parse_replies};
use datardo_features::search::model::run::{SearchEvent, is_running, next_to_read, run_after, start_run};
use datardo_features::search::scan::{
    BATCH_SIZE, PROGRESS_INTERVAL_MS, ScanLooking, is_report_due, scan_ended, scan_failed, scanned, start_scan,
};
use datardo_features::search::text::{Wanted, wanted};
use datardo_features::search::types::{CollectionScan, SearchCollection, SearchInput, SearchRun};
use datardo_runner::Thrown;
use datardo_runner::ports::{CancellationToken, PortFuture};
use datardo_shared::engine_request::{ConnectionRequest, EngineRequest, MongoRequest};
use datardo_shared::ids::ConnectionId;
use datardo_shared::json::{Json, JsonObject};
use futures_util::StreamExt;
use futures_util::stream::FuturesUnordered;
use serde_json::json;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// Sends a request on its connection; `cancel` stops the wait.
pub type SendRequest =
    Arc<dyn Fn(ConnectionRequest, CancellationToken) -> PortFuture<'static, Result<Json, Thrown>> + Send + Sync>;

/// Sends a request that closes a cursor, with a wait of its own; what it answers changes nothing.
pub type CloseRequest = Arc<dyn Fn(ConnectionRequest) -> PortFuture<'static, ()> + Send + Sync>;

/// Which collections of a search changed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Changed<'a> {
    /// Every one of them: the head and the collections are told again.
    All,
    /// These, by their index.
    Scans(&'a [usize]),
}

/// Who follows a search: told its head, and the collections whose scan changed.
pub type SearchChanged = Arc<dyn Fn(&SearchRun, Changed<'_>) + Send + Sync>;

/// What a search needs: the engines, the time, and who follows it.
#[derive(Clone)]
pub struct SearchRunPorts {
    /// Sends a request.
    pub send: SendRequest,
    /// Closes a cursor.
    pub close: CloseRequest,
    /// The time now, in milliseconds since 1970.
    pub now: Arc<dyn Fn() -> f64 + Send + Sync>,
    /// The search changed: its head, and the collections whose scan changed.
    pub changed: SearchChanged,
}

/// One search to carry out.
#[derive(Clone, PartialEq, Debug)]
pub struct SearchAsked {
    /// Which search.
    pub id: f64,
    /// The connection.
    pub connection: ConnectionId,
    /// What the page searches with.
    pub input: SearchInput,
    /// The database searched alone when the user may not list the databases.
    pub fallback: String,
    /// The keys the connection excluded from searches when the search started (`tree.excluded`).
    pub exclusions: Vec<String>,
}

/// The search as it goes, and the cursors open now.
struct Going {
    run: SearchRun,
    /// The cursors open now, in the order they were opened, with the collection each reads.
    cursors: Vec<(String, SearchCollection)>,
    pending: BTreeSet<usize>,
    timer: Option<tokio::task::JoinHandle<()>>,
    last_report: f64,
}

struct Search {
    ports: SearchRunPorts,
    asked: SearchAsked,
    going: Mutex<Going>,
}

fn lock(mutex: &Mutex<Going>) -> MutexGuard<'_, Going> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Search {
    fn run(&self) -> SearchRun {
        lock(&self.going).run.clone()
    }

    fn now(&self) -> f64 {
        (self.ports.now)()
    }

    /// Applies an event and tells it: at once for the whole search, at most every 200 ms for a collection.
    fn apply(self: &Arc<Self>, event: &SearchEvent, index: Option<usize>) {
        let mut going = lock(&self.going);
        // What `run_after` gives back unchanged: an event of another search, or one after its end.
        if event.search() != going.run.id || !is_running(&going.run) {
            return;
        }
        going.run = run_after(&going.run, event);
        let Some(index) = index else {
            self.flush_locked(&mut going);
            (self.ports.changed)(&going.run, Changed::All);
            return;
        };
        going.pending.insert(index);
        if going.timer.is_none() {
            #[allow(clippy::cast_precision_loss)]
            let wait = (going.last_report + PROGRESS_INTERVAL_MS as f64 - self.now()).max(0.0);
            let search = Arc::clone(self);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let wait = Duration::from_millis(wait as u64);
            going.timer = tokio::runtime::Handle::try_current().ok().map(|runtime| {
                runtime.spawn(async move {
                    tokio::time::sleep(wait).await;
                    let mut going = lock(&search.going);
                    going.timer = None;
                    search.flush_locked(&mut going);
                })
            });
            if going.timer.is_none() {
                self.flush_locked(&mut going);
            }
        }
    }

    /// Tells what waits to be told.
    fn flush(&self) {
        let mut going = lock(&self.going);
        self.flush_locked(&mut going);
    }

    fn flush_locked(&self, going: &mut Going) {
        if let Some(timer) = going.timer.take() {
            timer.abort();
        }
        if going.pending.is_empty() {
            return;
        }
        let indices: Vec<usize> = std::mem::take(&mut going.pending).into_iter().collect();
        going.last_report = self.now();
        (self.ports.changed)(&going.run, Changed::Scans(&indices));
    }

    /// A request on the collection of a scan.
    fn on(&self, collection: &SearchCollection, method: &str, arguments: Vec<Json>) -> ConnectionRequest {
        ConnectionRequest {
            connection: self.asked.connection.clone(),
            request: EngineRequest::Mongodb(MongoRequest {
                database: collection.database.clone(),
                collection: Some(collection.collection.clone()),
                method: method.to_owned(),
                arguments,
                limit: None,
                time_limit_ms: None,
                session: None,
            }),
        }
    }

    /// Closes a cursor kept by the engine; what fails to close is given up, as the search no longer reads it.
    async fn close_cursor(&self, cursor: &str) {
        let collection = {
            let mut going = lock(&self.going);
            let found = going.cursors.iter().position(|(each, _)| each == cursor);
            found.map(|place| going.cursors.remove(place).1)
        };
        let Some(collection) = collection else { return };
        (self.ports.close)(self.on(&collection, "closeCursor", vec![json!(cursor)])).await;
    }
}

fn failure_message(error: &Thrown) -> String {
    crate::app_reads::message_of(error)
}

/// The replies of the listing, each request after the replies before it; a failure is a reply of its own.
async fn listed(search: &Search, cancel: &CancellationToken) -> Result<CollectionsRead, Thrown> {
    let asked = &search.asked;
    let mut args = JsonObject::new();
    args.insert("connection".to_owned(), json!(asked.connection.as_str()));
    if let Some(database) = &asked.input.database {
        args.insert("database".to_owned(), json!(database));
        args.insert("collections".to_owned(), json!(asked.input.collections));
    }
    args.insert("views".to_owned(), json!(asked.input.views));
    args.insert("fallback".to_owned(), json!(asked.fallback));
    args.insert("exclusions".to_owned(), json!(asked.exclusions));
    let args = Json::Object(args);
    let mut replies = Vec::new();
    let mut next = vec![first_request(&args)];
    while !next.is_empty() {
        for request in next {
            if cancel.is_cancelled() {
                return Err(Thrown::cancelled());
            }
            let reply = match (search.ports.send)(request, cancel.clone()).await {
                Ok(reply) => reply,
                Err(_) if cancel.is_cancelled() => return Err(Thrown::cancelled()),
                Err(error) => json!({ "kind": "error", "message": failure_message(&error) }),
            };
            replies.push(reply);
        }
        next = next_requests(&args, &replies);
    }
    Ok(parse_replies(&replies, &args))
}

/// The collection a scan starts on, its scan told: what a read of it starts with.
fn begin(search: &Arc<Search>, index: usize) -> Option<(SearchCollection, CollectionScan)> {
    let collection = search.run().scans.get(index)?.collection.clone();
    let scan = start_scan(&collection);
    tell(search, index, &scan);
    Some((collection, scan))
}

fn tell(search: &Arc<Search>, index: usize, scan: &CollectionScan) {
    let event = SearchEvent::Scanned { search: search.asked.id, index, scan: scan.clone(), at: search.now() };
    search.apply(&event, Some(index));
}

/// Reads one collection to its end or to **Read**, batch by batch, telling its news.
async fn read_collection(
    search: &Arc<Search>,
    index: usize,
    begun: (SearchCollection, CollectionScan),
    looking: &ScanLooking,
    cancel: &CancellationToken,
) {
    let (collection, mut scan) = begun;
    let read = search.asked.input.read;
    let mut options = JsonObject::new();
    options.insert("batchSize".to_owned(), json!({ "$numberInt": BATCH_SIZE.to_string() }));
    if read > 0 {
        options.insert("limit".to_owned(), json!(read));
    }
    let open = search.on(&collection, "openCursor", vec![json!("find"), json!([{}, options]), json!([])]);
    let outcome = async {
        let opened = (search.ports.send)(open, cancel.clone()).await?;
        let Some(cursor) = opened.get("cursor").and_then(Json::as_str).map(str::to_owned) else {
            return Err(Thrown::message("The server opened no cursor."));
        };
        lock(&search.going).cursors.push((cursor.clone(), collection.clone()));
        let batches = read_batches(search, index, (&collection, &cursor), &mut scan, looking, cancel).await;
        search.close_cursor(&cursor).await;
        tell(search, index, &scan_ended(&batches?, read));
        Ok(())
    }
    .await;
    if let Err(error) = outcome
        && !cancel.is_cancelled()
    {
        tell(search, index, &scan_failed(&scan, &failure_message(&error)));
    }
}

/// The batches of a cursor until it is exhausted or gave **Read**: the scan they made. A batch is told when it is
/// news for the page, and `told` is then the scan told, which a read that fails ends with.
async fn read_batches(
    search: &Arc<Search>,
    index: usize,
    (collection, cursor): (&SearchCollection, &str),
    told: &mut CollectionScan,
    looking: &ScanLooking,
    cancel: &CancellationToken,
) -> Result<CollectionScan, Thrown> {
    let read = search.asked.input.read;
    let mut scan = told.clone();
    loop {
        let next = search.on(collection, "cursorNext", vec![json!(cursor), json!(BATCH_SIZE)]);
        let reply = (search.ports.send)(next, cancel.clone()).await?;
        let documents: Vec<JsonObject> = reply
            .get("documents")
            .and_then(Json::as_array)
            .map(|documents| documents.iter().filter_map(Json::as_object).cloned().collect())
            .unwrap_or_default();
        let after = scanned(&scan, &documents, looking);
        if is_report_due(&scan, &after) {
            tell(search, index, &after);
            after.clone_into(told);
        }
        scan = after;
        let exhausted = reply.get("exhausted") == Some(&Json::Bool(true));
        if exhausted || documents.is_empty() || (read > 0 && scan.read >= f64::from(read)) {
            return Ok(scan);
        }
    }
}

/// Reads the collections listed, three at a time, until each has ended or the search is stopped.
async fn read_all(search: &Arc<Search>, looking: &ScanLooking, cancel: &CancellationToken) {
    let mut reading = FuturesUnordered::new();
    loop {
        for index in next_to_read(&search.run()) {
            if let Some(begun) = begin(search, index) {
                reading.push(read_collection(search, index, begun, looking, cancel));
            }
        }
        if reading.is_empty() || cancel.is_cancelled() {
            return;
        }
        tokio::select! {
            _ = reading.next() => {}
            () = cancel.cancelled() => {}
        }
    }
}

/// Stops the search: what was found stays, *stopped*; every cursor still open is closed at once.
async fn stopped(search: &Arc<Search>) {
    search.apply(&SearchEvent::Stopped { search: search.asked.id, at: search.now() }, None);
    let cursors: Vec<String> = lock(&search.going).cursors.iter().map(|(cursor, _)| cursor.clone()).collect();
    futures_util::future::join_all(cursors.iter().map(|cursor| search.close_cursor(cursor))).await;
}

fn list_failed(search: &Arc<Search>, message: String) {
    search.apply(&SearchEvent::ListFailed { search: search.asked.id, message, at: search.now() }, None);
}

/// Carries out a search to its end, or until `cancel` stops it; the search as it ended.
pub async fn run_search(ports: SearchRunPorts, asked: SearchAsked, cancel: CancellationToken) -> SearchRun {
    let now = (ports.now)();
    let going = Going {
        run: start_run(asked.id, &asked.input, now),
        cursors: Vec::new(),
        pending: BTreeSet::new(),
        timer: None,
        last_report: 0.0,
    };
    let search = Arc::new(Search { ports, asked, going: Mutex::new(going) });
    (search.ports.changed)(&search.run(), Changed::All);
    let input = &search.asked.input;
    let wanted = wanted(&input.text, input.mode, input.match_case);
    if let Wanted::Error { message } = &wanted {
        list_failed(&search, message.clone());
        return search.run();
    }
    let looking = ScanLooking::new(&wanted, input.field_names);
    match listed(&search, &cancel).await {
        Ok(CollectionsRead::Error { message }) => {
            list_failed(&search, message);
            return search.run();
        }
        Ok(CollectionsRead::Collections { collections, excluded }) => {
            #[allow(clippy::cast_precision_loss)]
            let excluded = Some(excluded as f64);
            let event = SearchEvent::Listed { search: search.asked.id, collections, excluded, at: search.now() };
            search.apply(&event, None);
            read_all(&search, &looking, &cancel).await;
        }
        Err(error) => {
            if !cancel.is_cancelled() {
                list_failed(&search, failure_message(&error));
            }
        }
    }
    if cancel.is_cancelled() && is_running(&search.run()) {
        stopped(&search).await;
    }
    search.flush();
    search.run()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;
    use datardo_features::search::types::{RunState, SearchMode, first_input};

    /// The replies of a fake server: `listCollections` of `shop` gives two collections; each cursor gives its
    /// documents in one batch.
    fn fake_send(sent: Arc<Mutex<Vec<String>>>) -> SendRequest {
        Arc::new(move |request: ConnectionRequest, _cancel| {
            let sent = Arc::clone(&sent);
            Box::pin(async move {
                let EngineRequest::Mongodb(request) = request.request else { return Ok(Json::Null) };
                let collection = request.collection.clone().unwrap_or_default();
                sent.lock().unwrap().push(format!("{} {collection}", request.method));
                Ok(match request.method.as_str() {
                    "listCollections" => json!([
                        { "name": "orders", "type": "collection" },
                        { "name": "users", "type": "collection" }
                    ]),
                    "estimatedDocumentCount" => json!(2),
                    "openCursor" => json!({ "cursor": format!("cursor-{collection}") }),
                    "cursorNext" if collection == "orders" => json!({
                        "documents": [{ "_id": 1, "name": "mario rossi" }, { "_id": 2, "name": "anna" }],
                        "exhausted": true
                    }),
                    "cursorNext" => json!({ "documents": [{ "_id": 3, "name": "luigi" }], "exhausted": true }),
                    _ => Json::Null,
                })
            })
        })
    }

    fn ports(sent: Arc<Mutex<Vec<String>>>, told: Arc<Mutex<Vec<String>>>) -> SearchRunPorts {
        let closing = Arc::clone(&sent);
        SearchRunPorts {
            send: fake_send(sent),
            close: Arc::new(move |request| {
                let closing = Arc::clone(&closing);
                Box::pin(async move {
                    if let EngineRequest::Mongodb(request) = request.request {
                        closing.lock().unwrap().push(format!("{} {}", request.method, request.arguments[0]));
                    }
                })
            }),
            now: Arc::new(|| 1000.0),
            changed: Arc::new(move |run, changed| {
                told.lock().unwrap().push(format!("{:?} {changed:?}", run.state));
            }),
        }
    }

    fn asked(text: &str) -> SearchAsked {
        let input = SearchInput {
            text: text.to_owned(),
            mode: SearchMode::Contains,
            database: Some("shop".to_owned()),
            ..first_input()
        };
        SearchAsked {
            id: 1.0,
            connection: ConnectionId::from("c-1"),
            input,
            fallback: "test".to_owned(),
            exclusions: Vec::new(),
        }
    }

    mod search_scan {
        use super::*;

        #[tokio::test]
        async fn lists_the_collections_reads_each_through_a_cursor_and_closes_it() {
            let sent = Arc::new(Mutex::new(Vec::new()));
            let told = Arc::new(Mutex::new(Vec::new()));
            let run =
                run_search(ports(Arc::clone(&sent), Arc::clone(&told)), asked("mario"), CancellationToken::new()).await;
            assert_eq!(run.state, RunState::Done);
            assert_eq!(run.scans.len(), 2);
            assert_eq!(run.scans[0].found, 1.0);
            assert_eq!(run.scans[1].read, 1.0);
            let sent = sent.lock().unwrap().clone();
            assert!(sent.contains(&"closeCursor \"cursor-orders\"".to_owned()), "{sent:?}");
            assert!(sent.contains(&"closeCursor \"cursor-users\"".to_owned()), "{sent:?}");
            assert_eq!(told.lock().unwrap().first().map(String::as_str), Some("Listing All"));
        }

        #[tokio::test]
        async fn says_a_blank_text_finds_nothing_without_listing() {
            let sent = Arc::new(Mutex::new(Vec::new()));
            let told = Arc::new(Mutex::new(Vec::new()));
            let run = run_search(ports(Arc::clone(&sent), told), asked("  "), CancellationToken::new()).await;
            assert_eq!(run.state, RunState::Error);
            assert_eq!(run.error.as_deref(), Some("Type something to search."));
            assert!(sent.lock().unwrap().is_empty());
        }

        #[tokio::test]
        async fn a_search_stopped_before_it_starts_is_stopped() {
            let sent = Arc::new(Mutex::new(Vec::new()));
            let told = Arc::new(Mutex::new(Vec::new()));
            let cancel = CancellationToken::new();
            cancel.cancel();
            let run = run_search(ports(sent, told), asked("mario"), cancel).await;
            assert_eq!(run.state, RunState::Stopped);
        }
    }
}
