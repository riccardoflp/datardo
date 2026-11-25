//! Ported from `src/features/console/history.ts`
//! Feature: console.history
//!
//! The commands run in the console of a connection, kept between starts, so that `Up` brings back what was typed the
//! day before. A line is kept once it was sent to the server, as it was typed without the spaces at its ends; a line
//! with a secret argument, any `AUTH` and any `HELLO` with the word `AUTH` are never kept (D43).

use super::parse_line::{ReadLine, command_arguments};
use super::secret_arguments::holds_secret;
use datardo_shared::text_units::js_trim;
use serde::{Deserialize, Serialize};

/// How many commands are kept for each connection by default (`datardo.console.historySize`, Datardo's choice).
pub const DEFAULT_HISTORY_SIZE: usize = 500;

/// Feature: console.history — the history after `line` was sent, `secrets` being its secret positions.
#[must_use]
pub fn history_after(history: &[String], line: &str, secrets: &[usize], size: i64) -> Vec<String> {
    let Ok(size) = usize::try_from(size) else {
        return vec![];
    };
    if size == 0 {
        return vec![];
    }
    let kept = js_trim(line);
    let never_kept = kept.is_empty()
        || !secrets.is_empty()
        || match command_arguments(kept) {
            ReadLine::Invalid { .. } => true,
            ReadLine::Arguments { arguments, .. } => holds_secret(&arguments),
        };
    let mut after = history.to_vec();
    if !never_kept && history.last().map(String::as_str) != Some(kept) {
        after.push(kept.to_owned());
    }
    let over = after.len().saturating_sub(size);
    after.split_off(over)
}

/// Where `Up` and `Down` are in the history: the line shown, and what was being typed before the first `Up`.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct HistoryBrowsing {
    /// The index of the line shown, from the oldest; none while what is typed is shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<usize>,
    /// What was being typed before the first `Up`.
    pub typed: String,
}

/// Not going through the history.
pub const NOT_BROWSING: HistoryBrowsing = HistoryBrowsing { place: None, typed: String::new() };

/// Which way `Up` and `Down` go.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    /// `Up`.
    Older,
    /// `Down`.
    Newer,
}

/// The line shown, and where the browsing is then.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct Browsed {
    /// Where the browsing is.
    pub browsing: HistoryBrowsing,
    /// The line shown.
    pub line: String,
}

/// The line `Up` (older) or `Down` (newer) shows, and where the browsing is then. `Down` past the newest brings back
/// what was being typed before the first `Up`; `Up` on the oldest stays on it.
#[must_use]
pub fn browse_history(history: &[String], browsing: &HistoryBrowsing, input: &str, direction: Direction) -> Browsed {
    let typed = if browsing.place.is_none() { input.to_owned() } else { browsing.typed.clone() };
    let unchanged = || Browsed { browsing: browsing.clone(), line: input.to_owned() };
    match direction {
        Direction::Older => {
            let place = match browsing.place {
                None => history.len().checked_sub(1),
                Some(place) => Some(place.saturating_sub(1)),
            };
            match place.and_then(|place| history.get(place).map(|line| (place, line))) {
                Some((place, line)) => {
                    Browsed { browsing: HistoryBrowsing { place: Some(place), typed }, line: line.clone() }
                }
                None => unchanged(),
            }
        }
        Direction::Newer => {
            let Some(place) = browsing.place.map(|place| place + 1) else {
                return unchanged();
            };
            match history.get(place) {
                Some(line) => Browsed { browsing: HistoryBrowsing { place: Some(place), typed }, line: line.clone() },
                None => Browsed { browsing: NOT_BROWSING, line: typed },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::console::parse_line::arguments_or_none;
    use crate::console::secret_arguments::secret_arguments;

    fn sent(history: &[&str], line: &str, size: i64) -> Vec<String> {
        let history: Vec<String> = history.iter().map(|each| (*each).to_owned()).collect();
        history_after(&history, line, &secret_arguments(&arguments_or_none(js_trim(line))), size)
    }

    fn lines(history: &[&str]) -> Vec<String> {
        history.iter().map(|each| (*each).to_owned()).collect()
    }

    mod console_history {
        use super::*;

        #[test]
        fn gives_each_row_of_the_table_its_history() {
            assert_eq!(sent(&[], "GET greeting", 500), ["GET greeting"]);
            assert_eq!(sent(&["GET greeting"], "GET greeting", 500), ["GET greeting"]);
            assert_eq!(sent(&["GET greeting"], "  SET a 1  ", 500), ["GET greeting", "SET a 1"]);
            assert_eq!(
                sent(&["GET greeting", "SET a 1"], "GET greeting", 500),
                ["GET greeting", "SET a 1", "GET greeting"]
            );
            assert_eq!(sent(&["GET greeting"], "AUTH app s3cret", 500), ["GET greeting"]);
            assert_eq!(sent(&["GET greeting"], "CONFIG SET requirepass s3cret", 500), ["GET greeting"]);
            assert_eq!(
                sent(&["GET greeting"], "CONFIG SET maxmemory 1gb", 500),
                ["GET greeting", "CONFIG SET maxmemory 1gb"]
            );
            assert_eq!(sent(&["a", "b"], "c", 2), ["b", "c"]);
            assert_eq!(sent(&["a", "b"], "c", 0), Vec::<String>::new());
        }

        #[test]
        fn never_keeps_an_auth_a_hello_with_auth_or_a_line_that_holds_a_secret() {
            assert_eq!(sent(&[], "AUTH", 500), Vec::<String>::new());
            assert_eq!(sent(&[], "hello 3 auth app s3cret", 500), Vec::<String>::new());
            assert_eq!(sent(&[], "ACL SETUSER app on >s3cret", 500), Vec::<String>::new());
            assert_eq!(sent(&[], "SET k \"never closed", 500), Vec::<String>::new());
        }

        #[test]
        fn after_get_a_get_b_get_c_up_up_shows_get_b_down_shows_get_c_down_again_shows_the_empty_input() {
            let history = lines(&["GET a", "GET b", "GET c"]);
            let mut browsing = NOT_BROWSING;
            let mut line = String::new();
            for direction in [Direction::Older, Direction::Older] {
                Browsed { browsing, line } = browse_history(&history, &browsing, &line, direction);
            }
            assert_eq!(line, "GET b");
            Browsed { browsing, line } = browse_history(&history, &browsing, &line, Direction::Newer);
            assert_eq!(line, "GET c");
            Browsed { browsing, line } = browse_history(&history, &browsing, &line, Direction::Newer);
            assert_eq!(line, "");
            assert_eq!(browsing, NOT_BROWSING);
        }

        #[test]
        fn with_get_x_typed_and_not_run_up_then_down_shows_get_x_again() {
            let history = lines(&["GET a"]);
            let up = browse_history(&history, &NOT_BROWSING, "GET x", Direction::Older);
            assert_eq!(up.line, "GET a");
            assert_eq!(browse_history(&history, &up.browsing, &up.line, Direction::Newer).line, "GET x");
        }

        #[test]
        fn keeps_the_history_of_each_connection_apart_the_history_is_the_input_per_connection() {
            let local = sent(&[], "GET local", 500);
            assert_eq!(browse_history(&[], &NOT_BROWSING, "", Direction::Older).line, "");
            assert_eq!(browse_history(&local, &NOT_BROWSING, "", Direction::Older).line, "GET local");
        }
    }
}
