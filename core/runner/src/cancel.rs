//! `runner.cancel`: stops work in progress. The work's token is cancelled; a plan stops before its next step (or after
//! the batch in progress), a read stops being waited for at once. A plan of one step that has been sent cannot be
//! cancelled, and its item says why. Ported from `src/runner/cancel.ts`.

use crate::ports::CancellationToken;
use crate::thrown::Thrown;
use std::future::Future;

/// Waits for `future`, or stops waiting at once when `cancel` is cancelled.
///
/// # Errors
/// What the future failed with, or [`Thrown::Cancelled`].
pub async fn unless_cancelled<T, F>(future: F, cancel: &CancellationToken) -> Result<T, Thrown>
where
    F: Future<Output = Result<T, Thrown>>,
{
    if cancel.is_cancelled() {
        return Err(Thrown::cancelled());
    }
    tokio::select! {
        result = future => result,
        () = cancel.cancelled() => Err(Thrown::cancelled()),
    }
}
