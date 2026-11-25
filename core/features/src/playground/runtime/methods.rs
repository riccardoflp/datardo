//! Ported from `src/features/playground/runtime/methods.ts`
//! The methods a script has on each object of the runtime (`playground.runtime`): the database, a collection, a
//! cursor, the connection and a session, each with the text autocomplete inserts (`|` is where the caret lands), and
//! the lists `playground.writes` checks. Ported from Mongoster's `src/playground/shell.ts` (`Shell.dbProxy`,
//! `Shell.collection`, `ShellCursor`, `ShellMongo`, `ShellSession`, `READ_COMMANDS`, `WRITE_STAGES`).

/// A method and the text autocomplete inserts for it, with `|` for the caret: `(name, template)`.
pub type MethodWord = (&'static str, &'static str);

/// The methods of `db`, in the order autocomplete lists them after the collections.
pub const DATABASE_WORDS: &[MethodWord] = &[
    ("getCollection", "getCollection(\"|\")"),
    ("getCollectionNames", "getCollectionNames(|)"),
    ("getCollectionInfos", "getCollectionInfos({ |})"),
    ("getName", "getName(|)"),
    ("getSiblingDB", "getSiblingDB(\"|\")"),
    ("getMongo", "getMongo(|)"),
    ("aggregate", "aggregate([|])"),
    ("runCommand", "runCommand({ |})"),
    ("adminCommand", "adminCommand({ |})"),
    ("stats", "stats(|)"),
    ("serverStatus", "serverStatus(|)"),
    ("version", "version(|)"),
    ("currentOp", "currentOp(|)"),
    ("createCollection", "createCollection(\"|\")"),
    ("createView", "createView(\"|\", \"\", [])"),
    ("dropDatabase", "dropDatabase(|)"),
];

/// Every method of `db` (`playground.runtime`): those autocomplete lists, and `hostInfo`, which its worked example leaves
/// out. A database of a session has `getSession` too. Any other name is the collection of that name.
pub const DATABASE_METHODS: &[&str] = &[
    "getCollection",
    "getCollectionNames",
    "getCollectionInfos",
    "getName",
    "getSiblingDB",
    "getMongo",
    "aggregate",
    "runCommand",
    "adminCommand",
    "stats",
    "serverStatus",
    "version",
    "currentOp",
    "createCollection",
    "createView",
    "dropDatabase",
    "hostInfo",
];

/// The methods of a collection, reading then writing, in the order autocomplete lists them.
pub const COLLECTION_WORDS: &[MethodWord] = &[
    ("getName", "getName(|)"),
    ("getFullName", "getFullName(|)"),
    ("find", "find({ |})"),
    ("findOne", "findOne({ |})"),
    ("aggregate", "aggregate([|])"),
    ("countDocuments", "countDocuments({ |})"),
    ("count", "count({ |})"),
    ("estimatedDocumentCount", "estimatedDocumentCount(|)"),
    ("distinct", "distinct(\"|\")"),
    ("getIndexes", "getIndexes(|)"),
    ("getSearchIndexes", "getSearchIndexes(|)"),
    ("stats", "stats(|)"),
    ("explain", "explain(|)"),
    ("insertOne", "insertOne({ |})"),
    ("insertMany", "insertMany([|])"),
    ("insert", "insert({ |})"),
    ("updateOne", "updateOne({ |}, { $set: { } })"),
    ("updateMany", "updateMany({ |}, { $set: { } })"),
    ("replaceOne", "replaceOne({ |}, { })"),
    ("deleteOne", "deleteOne({ |})"),
    ("deleteMany", "deleteMany({ |})"),
    ("findOneAndUpdate", "findOneAndUpdate({ |}, { $set: { } })"),
    ("findOneAndReplace", "findOneAndReplace({ |}, { })"),
    ("findOneAndDelete", "findOneAndDelete({ |})"),
    ("bulkWrite", "bulkWrite([|])"),
    ("createIndex", "createIndex({ |})"),
    ("createIndexes", "createIndexes([|])"),
    ("dropIndex", "dropIndex(\"|\")"),
    ("dropIndexes", "dropIndexes(|)"),
    ("createSearchIndex", "createSearchIndex(\"|\", { })"),
    ("updateSearchIndex", "updateSearchIndex(\"|\", { })"),
    ("dropSearchIndex", "dropSearchIndex(\"|\")"),
    ("drop", "drop(|)"),
    ("renameCollection", "renameCollection(\"|\")"),
];

/// The methods of a collection.
pub const COLLECTION_METHODS: &[&str] = &[
    "getName",
    "getFullName",
    "find",
    "findOne",
    "aggregate",
    "countDocuments",
    "count",
    "estimatedDocumentCount",
    "distinct",
    "getIndexes",
    "getSearchIndexes",
    "stats",
    "explain",
    "insertOne",
    "insertMany",
    "insert",
    "updateOne",
    "updateMany",
    "replaceOne",
    "deleteOne",
    "deleteMany",
    "findOneAndUpdate",
    "findOneAndReplace",
    "findOneAndDelete",
    "bulkWrite",
    "createIndex",
    "createIndexes",
    "dropIndex",
    "dropIndexes",
    "createSearchIndex",
    "updateSearchIndex",
    "dropSearchIndex",
    "drop",
    "renameCollection",
];

/// The methods of a cursor autocomplete suggests, in its order.
pub const CURSOR_WORDS: &[MethodWord] = &[
    ("sort", "sort({ |})"),
    ("limit", "limit(|)"),
    ("skip", "skip(|)"),
    ("project", "project({ |})"),
    ("toArray", "toArray(|)"),
    ("count", "count(|)"),
    ("forEach", "forEach((document) => { |})"),
    ("map", "map((document) => |)"),
    ("hint", "hint({ |})"),
    ("collation", "collation({ |})"),
    ("maxTimeMS", "maxTimeMS(|)"),
    ("explain", "explain(|)"),
    ("hasNext", "hasNext(|)"),
    ("next", "next(|)"),
    ("itcount", "itcount(|)"),
];

/// The methods that shape a cursor and give it back: they send nothing.
pub const CURSOR_SHAPES: &[&str] = &[
    "sort",
    "limit",
    "skip",
    "project",
    "projection",
    "hint",
    "collation",
    "comment",
    "maxTimeMS",
    "batchSize",
    "allowDiskUse",
    "pretty",
    "map",
];

/// The methods that read a cursor. `size` is `count`; `forEach` and `for await` read it with `next`.
pub const CURSOR_READS: &[&str] = &["toArray", "forEach", "hasNext", "next", "count", "itcount", "size", "explain"];

/// The shaping methods the cursor of an aggregation lacks: *cursor.hint() is not available on this cursor*.
pub const MISSING_ON_AGGREGATION: &[&str] = &["hint", "collation", "comment", "allowDiskUse"];

/// Whether the cursor of an aggregation lacks a shaping method ([`MISSING_ON_AGGREGATION`]).
#[must_use]
pub fn is_missing_on_aggregation(name: &str) -> bool {
    MISSING_ON_AGGREGATION.contains(&name)
}

/// The methods of `db.getMongo()`.
pub const MONGO_WORDS: &[MethodWord] = &[
    ("startSession", "startSession(|)"),
    ("getDB", "getDB(\"|\")"),
    ("getDBNames", "getDBNames(|)"),
    ("getDBs", "getDBs(|)"),
];

/// The methods of a session.
pub const SESSION_WORDS: &[MethodWord] = &[
    ("getDatabase", "getDatabase(\"|\")"),
    ("startTransaction", "startTransaction(|)"),
    ("commitTransaction", "commitTransaction(|)"),
    ("abortTransaction", "abortTransaction(|)"),
    ("withTransaction", "withTransaction(() => { |})"),
    ("endSession", "endSession(|)"),
    ("inTransaction", "inTransaction(|)"),
    ("hasEnded", "hasEnded(|)"),
    ("getSessionId", "getSessionId(|)"),
    ("getClusterTime", "getClusterTime(|)"),
    ("getOperationTime", "getOperationTime(|)"),
    ("getMongo", "getMongo(|)"),
];

/// The methods of a collection that write to its documents: those published for redis-oplog.
pub const DOCUMENT_WRITES: &[&str] = &[
    "insertOne",
    "insertMany",
    "insert",
    "updateOne",
    "updateMany",
    "replaceOne",
    "deleteOne",
    "deleteMany",
    "findOneAndUpdate",
    "findOneAndReplace",
    "findOneAndDelete",
    "bulkWrite",
];

/// Whether a method of a collection writes to its documents ([`DOCUMENT_WRITES`]).
#[must_use]
pub fn is_document_write(name: &str) -> bool {
    DOCUMENT_WRITES.contains(&name)
}

/// Every method of a collection that writes, refused on a read-only connection (`playground.writes`): the
/// [`DOCUMENT_WRITES`], then those of the indexes and of the collection itself.
pub const COLLECTION_WRITES: &[&str] = &[
    "insertOne",
    "insertMany",
    "insert",
    "updateOne",
    "updateMany",
    "replaceOne",
    "deleteOne",
    "deleteMany",
    "findOneAndUpdate",
    "findOneAndReplace",
    "findOneAndDelete",
    "bulkWrite",
    "createIndex",
    "createIndexes",
    "dropIndex",
    "dropIndexes",
    "createSearchIndex",
    "updateSearchIndex",
    "dropSearchIndex",
    "drop",
    "renameCollection",
];

/// Whether a method of a collection writes ([`COLLECTION_WRITES`]).
#[must_use]
pub fn is_collection_write(name: &str) -> bool {
    COLLECTION_WRITES.contains(&name)
}

/// The methods of `db` that write, refused on a read-only connection.
pub const DATABASE_WRITES: &[&str] = &["createCollection", "createView", "dropDatabase"];

/// Whether a method of `db` writes ([`DATABASE_WRITES`]).
#[must_use]
pub fn is_database_write(name: &str) -> bool {
    DATABASE_WRITES.contains(&name)
}

/// The commands `runCommand` and `adminCommand` run on a read-only connection; any other is refused.
pub const READ_COMMANDS: &[&str] = &[
    "find",
    "aggregate",
    "count",
    "distinct",
    "listCollections",
    "listIndexes",
    "listDatabases",
    "dbStats",
    "collStats",
    "serverStatus",
    "buildInfo",
    "buildinfo",
    "ping",
    "hello",
    "isMaster",
    "ismaster",
    "explain",
    "connectionStatus",
    "hostInfo",
    "getParameter",
    "currentOp",
    "top",
    "getLog",
    "replSetGetStatus",
    "getCmdLineOpts",
    "validate",
    "dataSize",
    "listCommands",
    "whatsmyuri",
    "features",
    "getMore",
    "profile",
];

/// Whether `runCommand` and `adminCommand` run a command on a read-only connection ([`READ_COMMANDS`]).
#[must_use]
pub fn is_read_command(name: &str) -> bool {
    READ_COMMANDS.contains(&name)
}

/// The stages that make a pipeline write.
pub const WRITE_STAGES: &[&str] = &["$out", "$merge"];

#[cfg(test)]
mod tests {
    use super::*;

    mod methods {
        use super::*;

        #[test]
        fn has_every_method_of_db_that_autocomplete_lists_and_host_info() {
            let mut listed: Vec<&str> = DATABASE_WORDS.iter().map(|(name, _)| *name).collect();
            listed.push("hostInfo");
            assert_eq!(listed, DATABASE_METHODS);
        }

        #[test]
        fn has_every_method_of_a_collection_that_autocomplete_lists() {
            let listed: Vec<&str> = COLLECTION_WORDS.iter().map(|(name, _)| *name).collect();
            assert_eq!(listed, COLLECTION_METHODS);
        }

        #[test]
        fn refuses_the_document_writes_and_those_of_the_indexes_and_the_collection() {
            assert!(DOCUMENT_WRITES.iter().all(|name| is_collection_write(name)));
            assert_eq!(&COLLECTION_WRITES[..DOCUMENT_WRITES.len()], DOCUMENT_WRITES);
            assert!(is_document_write("bulkWrite"));
            assert!(!is_document_write("drop"));
            assert!(is_collection_write("drop"));
            assert!(!is_collection_write("find"));
            assert!(is_database_write("dropDatabase"));
            assert!(!is_database_write("stats"));
            assert!(is_read_command("ping"));
            assert!(!is_read_command("shutdown"));
            assert!(is_missing_on_aggregation("hint"));
            assert!(!is_missing_on_aggregation("sort"));
        }
    }
}
