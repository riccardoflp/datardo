//! Ported from `src/features/backup/restoring/summary.ts`
//! The message that ends a restore (`backup.restore`), done, cancelled or failed, from what the runner counted of its
//! fed steps, one per collection (`FedTotals`).

use crate::backup::restore::where_of;
use crate::backup::text::{RestoreTotals, restore_text as text};
use crate::transfer::ends::totals::{seconds_of, sentences, summed};
use datardo_shared::feature::{After, Context, Level, Plan};
use datardo_shared::feed::{FedEnd, FedTotals};
use datardo_shared::state::connections::saved_connection;

fn notify(level: Level, text: String) -> After {
    After::Notify { level, text, actions: None, details: None, element: None }
}

/// *Restored …*, *Restore into \<where\> cancelled after …*, *Restore into \<where\> failed: …*.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn restore_summary(context: &Context, _plan: &Plan, totals: &FedTotals) -> Vec<After> {
    let id = context.target.connection();
    let connection = id
        .map(|id| {
            saved_connection(&context.state.connections, id)
                .map_or_else(|| id.as_str().to_owned(), |saved| saved.saved.name.clone())
        })
        .unwrap_or_default();
    let place = where_of(context, &connection);
    let all = summed(totals);
    let failed_indexes: Vec<String> = totals
        .indexes
        .failed
        .iter()
        .map(|each| text::index_not_created(&format!("{}.{}: {}", each.on, each.index, each.error)))
        .collect();
    let counts = RestoreTotals {
        inserted: all.inserted as f64,
        skipped: all.duplicates as f64,
        failed: all.failed as f64,
        first_error: all.first_other_error.clone(),
        indexes: totals.indexes.created as f64,
        collections: totals.steps.iter().filter(|each| each.read > 0 || totals.ended == FedEnd::Done).count() as f64,
        index_errors: failed_indexes.clone(),
        not_restored: Vec::new(),
        recorded: totals.recorded as f64,
    };
    let summary = text::summary(&counts);
    let refresh: Vec<After> = id.map(|id| After::Refresh { connection: Some(id.clone()) }).into_iter().collect();
    if totals.ended == FedEnd::Cancelled {
        return refresh.into_iter().chain([notify(Level::Info, text::cancelled(&place, &summary))]).collect();
    }
    if totals.ended == FedEnd::Failed {
        let before = if all.inserted > 0 { text::restored_before(&summary) } else { String::new() };
        let failed = format!("{}{before}", text::failed(&place, totals.error.as_deref().unwrap_or_default()));
        return refresh.into_iter().chain([notify(Level::Error, failed)]).collect();
    }
    let mut databases: Vec<&str> = Vec::new();
    for each in &totals.steps {
        if !databases.contains(&each.database.as_str()) {
            databases.push(&each.database);
        }
    }
    let done = text::done(&summary, &connection, &databases.join(", "), &seconds_of(totals));
    let mut more = Vec::new();
    if all.duplicates > 0 {
        more.push(text::skipped(all.duplicates as f64));
    }
    if all.failed > 0 {
        more.push(text::failed_some(all.failed as f64, all.first_other_error.as_deref().unwrap_or_default()));
    }
    more.extend(failed_indexes.iter().cloned());
    if totals.recorded > 1 {
        more.push(text::UNDO_EACH.to_owned());
    }
    let warns = all.failed > 0 || !failed_indexes.is_empty();
    vec![notify(if warns { Level::Warning } else { Level::Success }, sentences(&done, &more))]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backup::testing::{context_on, default_state};
    use datardo_shared::feature::{NO_DANGER, Undo};
    use datardo_shared::json::Json;
    use datardo_shared::target::Target;

    // No test of `test/unit` reads these messages: the fixture of `scripts/fixtures/backup-restore.ts` holds what the
    // TypeScript said for totals of each end, on a database, a collection, a connection and the app.
    #[test]
    fn says_what_the_typescript_says_at_the_end_of_a_restore() {
        let fixture: Json = serde_json::from_str(include_str!("../../../tests/fixtures/backup/restore.json")).unwrap();
        let plan = Plan {
            title: String::new(),
            steps: Vec::new(),
            danger: NO_DANGER,
            touches: None,
            undo: Undo::Cannot { cannot: String::new() },
            publishes: false,
            after: Vec::new(),
        };
        let summaries = fixture["summaries"].as_object().unwrap();
        assert_eq!(summaries.len(), 20);
        for (name, each) in summaries {
            let target: Target = serde_json::from_value(each["target"].clone()).unwrap();
            let totals: FedTotals = serde_json::from_value(each["totals"].clone()).unwrap();
            let context = context_on(target, "backup.restore", default_state());
            let after = restore_summary(&context, &plan, &totals);
            assert_eq!(datardo_shared::json::to_json(&after), each["after"], "{name}");
        }
    }
}
