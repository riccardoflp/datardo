//! The errors of MongoDB as the engine gives them: the server's own message and code, with the facts the runner acts
//! on: the name of its code, its error labels (a transaction tried again on `TransientTransactionError`, a commit on
//! `UnknownTransactionCommitResult`), and the operations of an `insertMany` or a `bulkWrite` that failed. None of these
//! holds a secret; the message is masked after. Ported from `src/engines/mongodb/errors.ts`.

use crate::error::{EngineError, ErrorCode, MongoErrorFacts};
use bson::Bson;
use mongodb::error::{Error, ErrorKind, GridFsErrorKind, GridFsFileIdentifier, WriteFailure};

/// An error with the facts of MongoDB.
#[must_use]
pub fn mongo_error(message: impl Into<String>, code: Option<i64>, facts: MongoErrorFacts) -> EngineError {
    EngineError { message: message.into(), code: code.map(ErrorCode::Number), mongo: Some(Box::new(facts)) }
}

/// The message, code and name of code of an error of the driver: the server's own words when the server answered.
fn parts(error: &Error) -> (String, Option<i64>, Option<String>) {
    match error.kind.as_ref() {
        ErrorKind::Command(command) => {
            (command.message.clone(), Some(i64::from(command.code)), Some(command.code_name.clone()))
        }
        ErrorKind::Write(WriteFailure::WriteError(write)) => {
            (write.message.clone(), Some(i64::from(write.code)), write.code_name.clone())
        }
        ErrorKind::Write(WriteFailure::WriteConcernError(concern)) => {
            (concern.message.clone(), Some(i64::from(concern.code)), Some(concern.code_name.clone()))
        }
        ErrorKind::InsertMany(insert) => match insert.write_errors.as_ref().and_then(|errors| errors.first()) {
            Some(first) => (first.message.clone(), Some(i64::from(first.code)), first.code_name.clone()),
            None => match &insert.write_concern_error {
                Some(concern) => {
                    (concern.message.clone(), Some(i64::from(concern.code)), Some(concern.code_name.clone()))
                }
                None => (error.kind.to_string(), None, None),
            },
        },
        ErrorKind::Authentication { message, .. } => (message.clone(), Some(18), Some("AuthenticationFailed".into())),
        ErrorKind::InvalidArgument { message, .. } | ErrorKind::Transaction { message, .. } => {
            (message.clone(), None, None)
        }
        ErrorKind::Io(io) => (io.to_string(), None, None),
        ErrorKind::GridFs(kind) => (grid_fs_message(kind), None, None),
        other => (other.to_string(), None, None),
    }
}

/// An error of a GridFS download in the words of the TypeScript driver.
fn grid_fs_message(kind: &GridFsErrorKind) -> String {
    match kind {
        GridFsErrorKind::FileNotFound { identifier: GridFsFileIdentifier::Id(id), .. } => {
            let id = match id {
                Bson::ObjectId(id) => id.to_hex(),
                Bson::String(text) => text.clone(),
                other => other.to_string(),
            };
            format!("FileNotFound: file {id} was not found")
        }
        GridFsErrorKind::FileNotFound { identifier, .. } => format!("FileNotFound: file {identifier:?} was not found"),
        GridFsErrorKind::MissingChunk { n, .. } => format!("ChunkIsMissing: chunk {n} was not found"),
        GridFsErrorKind::WrongSizeChunk { actual_size, expected_size, .. } => {
            format!("ChunkIsWrongSize: Got unexpected length: {actual_size}, expected: {expected_size}")
        }
        GridFsErrorKind::WrongNumberOfChunks { actual_number, expected_number, .. } => {
            format!("ChunkIsMissing: Got {actual_number} chunks, expected: {expected_number}")
        }
        other => format!("{other:?}"),
    }
}

/// An error of the driver as an error of the engine, with its facts; its message is not masked yet.
#[must_use]
pub fn error_of(error: &Error) -> EngineError {
    let (message, code, code_name) = parts(error);
    let mut labels: Vec<String> = error.labels().iter().cloned().collect();
    labels.sort();
    let (failed_operations, failed_codes) = match error.kind.as_ref() {
        ErrorKind::InsertMany(insert) => insert
            .write_errors
            .iter()
            .flatten()
            .map(|each| (u64::try_from(each.index).unwrap_or(u64::MAX), i64::from(each.code)))
            .unzip(),
        _ => (Vec::new(), Vec::new()),
    };
    mongo_error(message, code, MongoErrorFacts { code_name, labels, failed_operations, failed_codes })
}

#[cfg(test)]
mod tests {
    use super::*;

    mod the_facts_of_an_error_of_mongodb {
        use super::*;

        #[test]
        fn its_code_as_a_number_its_name_its_labels() {
            let error = mongo_error(
                "conflict",
                Some(112),
                MongoErrorFacts {
                    code_name: Some("WriteConflict".into()),
                    labels: vec!["TransientTransactionError".into()],
                    ..MongoErrorFacts::default()
                },
            );
            assert_eq!(error.name(), "MongoEngineError");
            assert_eq!(error.code_number(), Some(112));
            assert_eq!(error.mongo.map(|facts| facts.labels), Some(vec!["TransientTransactionError".to_owned()]));
        }

        #[test]
        fn an_error_of_the_driver_gives_its_own_words() {
            let error = error_of(&Error::custom("nope"));
            assert_eq!(error.name(), "MongoEngineError");
            assert!(error.code.is_none());
        }

        #[test]
        fn an_error_of_another_kind_stays_as_it_was() {
            let cancelled = crate::error::cancelled();
            assert_eq!(cancelled.name(), "EngineError");
        }
    }
}
