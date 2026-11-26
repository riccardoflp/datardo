//! Ported from `src/main/transfer-feeds.ts` (the `generated` feed)
//!
//! The documents of a generated feed (`transfer.generate-values`): made one at a time from the analysis of a sample
//! and the options, with the same seed giving the same documents, and given in batches as they are made.

use crate::transfer_feeds::{Batcher, Give};
use datardo_features::backup::types::FeedBatches;
use datardo_features::transfer::generate::analysis::{SchemaSummary, is_schema_summary};
use datardo_features::transfer::generate_values::{GenerateOptions, document_generator, next_document};
use datardo_runner::Thrown;
use datardo_runner::ports::CancellationToken;
use datardo_shared::json::Json;

/// What documents are generated from: the analysis of a sample, the options and how many.
pub struct Generated {
    /// The analysis of a sample.
    pub analysis: Json,
    /// The options (`GenerateOptions`).
    pub options: Json,
    /// How many documents.
    pub count: u64,
}

/// Generated documents (`transfer.generate-values`), in order, in batches.
///
/// # Errors
/// An analysis or options that cannot be read, or a document that cannot be made.
pub fn generated_batches(
    generated: &Generated,
    batches: FeedBatches,
    cancel: &CancellationToken,
    give: &mut Give<'_>,
) -> Result<(), Thrown> {
    let unreadable = || Thrown::message("The analysis of the documents to generate cannot be read.");
    if !is_schema_summary(&generated.analysis) {
        return Err(unreadable());
    }
    let schema: SchemaSummary = serde_json::from_value(generated.analysis.clone()).map_err(|_| unreadable())?;
    let options: GenerateOptions =
        serde_json::from_value(generated.options.clone()).map_err(|error| Thrown::message(error.to_string()))?;
    let mut generator = document_generator(schema, &options);
    let mut batcher = Batcher::new(1, batches);
    for _ in 0..generated.count {
        if cancel.is_cancelled() {
            return Err(Thrown::cancelled());
        }
        let document = next_document(&mut generator).map_err(|failure| Thrown::message(failure.message))?;
        if let Some(batch) = batcher.add(0, Json::Object(document), 0)
            && !give(batch)
        {
            return Ok(());
        }
    }
    for batch in batcher.flush_all() {
        if !give(batch) {
            break;
        }
    }
    Ok(())
}
