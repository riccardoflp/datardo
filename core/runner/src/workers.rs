//! The analysis of a sample (`schema.analyze`) as the core runs it, off the threads that answer the window
//! (architecture, "Processes and threads"): the documents are given to a blocking thread of the runtime, which adds
//! them to the analysis [`ANALYSIS_BATCH`] at a time and looks between two batches at the token of **Cancel**
//! (`runner.cancel`), so that a cancelled analysis stops within one batch. Ported from
//! `src/runner/workers/analysis.ts` and `analysis-thread.ts`; the worker thread of Node is a thread of tokio's
//! blocking pool, and its flag in shared memory the cancellation token.

use crate::ports::CancellationToken;
use crate::thrown::Thrown;
use datardo_features::schema::analyze::{ANALYSIS_BATCH, AnalyzeOptions, start_analysis};
use datardo_features::schema::types::SchemaSummary;
use datardo_shared::json::Json;
use std::sync::Arc;

/// What is told, after each batch, of the number of documents analyzed so far.
pub type AnalysisProgress = Arc<dyn Fn(usize) + Send + Sync>;

/// Adds the documents a batch at a time, saying after each how far it is, and stops between two batches once
/// `cancel` is cancelled: the work of the thread.
///
/// # Errors
/// [`Thrown::Cancelled`].
pub fn analyze_in_batches(
    documents: &[Json],
    cancel: &CancellationToken,
    progress: Option<&AnalysisProgress>,
) -> Result<SchemaSummary, Thrown> {
    let mut analysis = start_analysis(AnalyzeOptions::default());
    for (index, batch) in documents.chunks(ANALYSIS_BATCH).enumerate() {
        if cancel.is_cancelled() {
            return Err(Thrown::cancelled());
        }
        analysis.add(batch);
        if let Some(progress) = progress {
            progress(documents.len().min((index + 1) * ANALYSIS_BATCH));
        }
    }
    if cancel.is_cancelled() {
        return Err(Thrown::cancelled());
    }
    Ok(analysis.summary())
}

/// The summary of the documents (`schema.analyze`), made on a blocking thread when the runtime has one, and here
/// otherwise.
///
/// # Errors
/// [`Thrown::Cancelled`], or the thread that failed.
pub async fn analyze_sample(
    documents: Vec<Json>,
    cancel: CancellationToken,
    progress: Option<AnalysisProgress>,
) -> Result<SchemaSummary, Thrown> {
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return analyze_in_batches(&documents, &cancel, progress.as_ref());
    };
    let thread = runtime.spawn_blocking(move || analyze_in_batches(&documents, &cancel, progress.as_ref()));
    thread.await.unwrap_or_else(|error| Err(Thrown::message(error.to_string())))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use serde_json::json;
    use std::sync::Mutex;

    fn documents(count: usize) -> Vec<Json> {
        (0..count).map(|index| json!({ "_id": index, "name": "a" })).collect()
    }

    mod schema_analyze_on_a_thread {
        use super::*;

        #[tokio::test]
        async fn analyzes_the_documents_in_batches_and_says_how_far_it_is() {
            let told = Arc::new(Mutex::new(Vec::new()));
            let kept = Arc::clone(&told);
            let progress: AnalysisProgress = Arc::new(move |done| kept.lock().unwrap().push(done));
            let summary = analyze_sample(documents(1200), CancellationToken::new(), Some(progress)).await.unwrap();
            assert_eq!(summary.analyzed, 1200);
            assert_eq!(*told.lock().unwrap(), vec![500, 1000, 1200]);
        }

        #[tokio::test]
        async fn stops_within_one_batch_once_cancelled() {
            let cancel = CancellationToken::new();
            let stop = cancel.clone();
            let progress: AnalysisProgress = Arc::new(move |_done| stop.cancel());
            let result = analyze_sample(documents(1200), cancel, Some(progress)).await;
            assert_eq!(result, Err(Thrown::cancelled()));
        }
    }
}
