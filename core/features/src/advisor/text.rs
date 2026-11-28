//! Ported from `src/features/advisor/text.ts`
//! The text of the interface of the Index advisor, word for word as the cards of `docs/features/advisor.md` write it
//! (R10.1). Each object of the TypeScript `text` is a module; each text that takes values is a function.
#![allow(missing_docs)]

use datardo_shared::js::js_number_text;
use datardo_shared::text_units::group_thousands;

#[allow(clippy::cast_precision_loss)]
fn thousands(count: u64) -> String {
    group_thousands(count as f64)
}

pub const PAGE: &str = "Index advisor";

/// The name of a tab: `Index advisor`, `Index advisor · shop`, `Index advisor · shop.orders`.
#[must_use]
pub fn tab(scope: Option<&str>) -> String {
    scope.map_or_else(|| "Index advisor".to_owned(), |scope| format!("Index advisor · {scope}"))
}

pub const OPEN_PLAN: &str = "Open the Index advisor";

pub mod commands {
    pub const SHOW: &str = "Index advisor";
    pub const TURN_ON_PROFILER: &str = "Turn on the profiler";
}

pub mod toolbar {
    pub const EVERY_DATABASE: &str = "every database";
}

pub mod sources {
    use super::thousands;

    #[must_use]
    pub fn log_unreadable(message: &str) -> String {
        format!("The server log can't be read: {message}")
    }

    #[must_use]
    pub fn profiler_off(database: &str) -> String {
        format!("The profiler of {database} is off: only the slow operations still in the server log are seen.")
    }

    #[must_use]
    pub fn profilers_off(count: u64) -> String {
        format!(
            "The profiler is off on {} databases: only the slow operations still in the server log are seen.",
            thousands(count)
        )
    }

    #[must_use]
    pub fn failed(what: &str, message: &str) -> String {
        format!("{what}: {message}")
    }
}

pub mod turn_on {
    use super::js_number_text;

    #[must_use]
    pub fn title(database: &str) -> String {
        format!("Turn on the profiler of {database}")
    }

    #[must_use]
    pub fn question(database: &str) -> String {
        format!("Turn on the profiler of {database}?")
    }

    #[must_use]
    pub fn says(database: &str, threshold: f64) -> String {
        format!(
            "Operations on {database} slower than {} ms will be recorded in {database}.system.profile (a small capped collection), so the advisor can see which queries need an index. Profiling adds a little work to slow operations; it can be turned off from the Monitor page.",
            js_number_text(threshold)
        )
    }

    pub const BUTTON: &str = "Turn on";
    pub const CANNOT_UNDO: &str = "It changes a setting of the server, not documents. The Slow queries section of the Monitor page turns the profiler off again.";

    #[must_use]
    pub fn done(database: &str, threshold: f64) -> String {
        format!(
            "The profiler of {database} records operations slower than {} ms. Use the application for a while, then refresh.",
            js_number_text(threshold)
        )
    }

    #[must_use]
    pub fn failed(message: &str) -> String {
        format!("Profiler not changed: {message}")
    }

    #[must_use]
    pub fn read_only(connection: &str) -> String {
        format!("The connection {connection} is read-only: the profiler can't be changed.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_the_tab_and_the_profiler_s_message_as_typescript_does() {
        assert_eq!(tab(None), "Index advisor");
        assert_eq!(tab(Some("shop.orders")), "Index advisor · shop.orders");
        assert_eq!(
            turn_on::done("shop", 12.5),
            "The profiler of shop records operations slower than 12.5 ms. Use the application for a while, then refresh."
        );
    }
}
