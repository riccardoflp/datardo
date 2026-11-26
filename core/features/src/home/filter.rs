//! Ported from `src/features/home/filter.ts`
//! Feature: home.filter. Narrows the cards to the connections that are looked for: by the words typed, found in a
//! connection's name, the name of its folder or its address (`home.address`), without regard to case or accents; and
//! by the engine chosen. The filter never changes the order of the cards.

use super::address::{AddressInput, address};
use crate::palette::rank::folded_text;
use datardo_shared::connection::ConnectionView;
use datardo_shared::engine_request::EngineName;
use datardo_shared::state::palette::EngineChoice;
use serde::Serialize;

/// For each engine, the number of connections that pass the text.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
pub struct EngineCounts {
    /// Every engine.
    pub all: usize,
    /// MongoDB.
    pub mongodb: usize,
    /// Redis.
    pub redis: usize,
}

/// What the filter gives: the connections shown, and for each engine the number that pass the text.
#[derive(Clone, PartialEq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Filtered<'a> {
    /// The connections shown, in their order.
    pub shown: Vec<&'a ConnectionView>,
    /// The number beside each engine.
    pub counts: EngineCounts,
    /// The engines are shown only when the saved connections are not all of one engine.
    pub engines_shown: bool,
}

/// Whether a connection holds every word of the text in its name, its folder or its address.
#[must_use]
pub fn passes_text(typed: &str, connection: &ConnectionView) -> bool {
    let folded = folded_text(typed);
    let words = folded.split(' ').filter(|word| !word.is_empty());
    let where_ = [
        connection.saved.name.clone(),
        connection.saved.folder.clone().unwrap_or_default(),
        address(&AddressInput::from(connection)),
    ]
    .map(|part| folded_text(&part));
    words.into_iter().all(|word| where_.iter().any(|part| part.contains(word)))
}

/// The connections whose cards are shown, and the number beside each engine.
#[must_use]
pub fn filter_connections<'a>(typed: &str, engine: EngineChoice, connections: &'a [ConnectionView]) -> Filtered<'a> {
    let by_text: Vec<&ConnectionView> =
        connections.iter().filter(|connection| passes_text(typed, connection)).collect();
    let first = connections.first().map(|connection| connection.saved.engine);
    let engines_shown = connections.iter().any(|connection| Some(connection.saved.engine) != first);
    // With the engines not shown, the one remembered cannot be changed back: every engine passes.
    let chosen = if engines_shown { engine } else { EngineChoice::All };
    let of = |name: EngineName| by_text.iter().filter(|connection| connection.saved.engine == name).count();
    let passes = |connection: &&&ConnectionView| match chosen {
        EngineChoice::All => true,
        EngineChoice::Mongodb => connection.saved.engine == EngineName::Mongodb,
        EngineChoice::Redis => connection.saved.engine == EngineName::Redis,
    };
    Filtered {
        shown: by_text.iter().filter(passes).copied().collect(),
        counts: EngineCounts { all: by_text.len(), mongodb: of(EngineName::Mongodb), redis: of(EngineName::Redis) },
        engines_shown,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::tab::testing::saved;

    fn connection(id: &str, name: &str, engine: EngineName, folder: Option<&str>, hosts: &str) -> ConnectionView {
        let mut connection = saved(id, name, engine);
        connection.saved.folder = folder.map(str::to_owned);
        connection.saved.hosts = hosts.to_owned();
        connection
    }

    fn connections() -> Vec<ConnectionView> {
        vec![
            connection("local", "Local", EngineName::Mongodb, None, "localhost:27017"),
            connection("cache-local", "Cache local", EngineName::Redis, None, "localhost:6379"),
            connection("staging", "Staging", EngineName::Mongodb, Some("Dev"), "staging.example.com:27017"),
            connection(
                "production",
                "Production",
                EngineName::Mongodb,
                Some("Live"),
                "app@db1.example.com:27017,db2.example.com:27017,db3.example.com:27017",
            ),
            connection(
                "cache-production",
                "Cache production",
                EngineName::Redis,
                Some("Live"),
                "cache.example.com:6380",
            ),
        ]
    }

    fn names(typed: &str, engine: EngineChoice) -> Vec<String> {
        let all = connections();
        filter_connections(typed, engine, &all).shown.iter().map(|connection| connection.saved.name.clone()).collect()
    }

    fn counts(typed: &str) -> EngineCounts {
        filter_connections(typed, EngineChoice::All, &connections()).counts
    }

    mod home_filter {
        use super::*;

        #[test]
        fn each_worked_example_shows_exactly_those_cards_and_those_numbers() {
            assert_eq!(names("", EngineChoice::All).len(), 5);
            assert_eq!(counts(""), EngineCounts { all: 5, mongodb: 3, redis: 2 });
            assert_eq!(names("", EngineChoice::Redis), ["Cache local", "Cache production"]);
            assert_eq!(names("local", EngineChoice::All), ["Local", "Cache local"]);
            assert_eq!(counts("local"), EngineCounts { all: 2, mongodb: 1, redis: 1 });
            assert_eq!(names("live", EngineChoice::All), ["Production", "Cache production"]);
            assert_eq!(names("live cache", EngineChoice::All), ["Cache production"]);
            assert_eq!(names("example", EngineChoice::Mongodb), ["Staging", "Production"]);
            assert_eq!(names("6380", EngineChoice::All), ["Cache production"]);
            assert!(names("zz", EngineChoice::All).is_empty());
            assert_eq!(counts("zz"), EngineCounts { all: 0, mongodb: 0, redis: 0 });
        }

        #[test]
        fn local_in_capitals_gives_the_same_cards_as_local() {
            assert_eq!(names("LOCAL", EngineChoice::All), names("local", EngineChoice::All));
        }

        #[test]
        fn with_only_mongodb_connections_saved_the_engines_are_not_shown() {
            let mongo: Vec<_> =
                connections().into_iter().filter(|connection| connection.saved.engine == EngineName::Mongodb).collect();
            let filtered = filter_connections("", EngineChoice::Redis, &mongo);
            assert!(!filtered.engines_shown);
            assert_eq!(filtered.shown.len(), 3);
            assert!(filter_connections("", EngineChoice::All, &connections()).engines_shown);
        }

        #[test]
        fn a_text_that_matches_the_user_name_of_a_connection_string_and_nothing_else_shows_no_card() {
            assert!(names("app", EngineChoice::All).is_empty());
        }
    }
}
