//! Ported from `src/features/server/unavailable.ts`
//! Feature: server.unavailable
//!
//! Turns the server's refusal of a command into a sentence that says whether the user lacks a permission (`NOPERM`,
//! an ACL user without the command), the server lacks the command (an older server, another server, a command
//! renamed or turned off), or the server is loading its data; and whether the automatic refresh sends the command
//! again. A permission or a command does not appear by itself, so those two are sent again only with **Refresh** and
//! when the section is chosen again.

use super::text;
use super::types::{PartRead, Unavailable, UnavailableKind, failure_of, read_part, redis_of};
use datardo_shared::engine_request::RedisReply;
use datardo_shared::feature::Reply;

fn kind_of(error: &str) -> UnavailableKind {
    let start = error.trim_start_matches(datardo_shared::js::is_js_space).to_lowercase();
    if start.starts_with("noperm") {
        return UnavailableKind::NotAllowed;
    }
    if start.starts_with("err unknown command") || start.starts_with("err unknown subcommand") {
        return UnavailableKind::NotThere;
    }
    if start.starts_with("loading") { UnavailableKind::Loading } else { UnavailableKind::Other }
}

/// Feature: server.unavailable — the sentence of the error reply of `command` (as the page sent it, with its
/// subcommand and without its arguments: `CLIENT LIST`), its kind, and whether it is tried again by itself.
#[must_use]
pub fn unavailable_sentence(command: &str, error: &str) -> Unavailable {
    let kind = kind_of(error);
    Unavailable {
        command: command.to_owned(),
        kind,
        sentence: text::unavailable(kind, command, error),
        retries: matches!(kind, UnavailableKind::Loading | UnavailableKind::Other),
    }
}

/// A part from its reply: the sentence of `command` when the reply is an error, the value `read` gives otherwise.
pub fn part_of<T>(command: &str, reply: Option<&Reply>, read: impl FnOnce(Option<&RedisReply>) -> T) -> PartRead<T> {
    match failure_of(reply) {
        None => read_part(read(redis_of(reply))),
        Some(failure) => PartRead::Unavailable(unavailable_sentence(command, &failure)),
    }
}

/// Whether the automatic refresh sends again the read of a part: never after a refusal that does not change by
/// itself.
#[must_use]
pub fn is_read_by_auto_refresh<T>(last: Option<&PartRead<T>>) -> bool {
    last.and_then(PartRead::unavailable).is_none_or(|unavailable| unavailable.retries)
}

#[cfg(test)]
mod tests {
    mod server_unavailable {
        use super::super::*;
        use crate::server::show::{ReadReason, ReadsInput, ServerPart, reads_of};
        use crate::server::testing::{cache_local, failed, recorded_text};
        use crate::server::types::ServerSection;
        use crate::server::{read_clients, read_config, read_info, read_memory, read_slow_log};
        use datardo_shared::json::Json;
        use std::collections::BTreeMap;

        fn sentence_of<T>(part: Option<&PartRead<T>>) -> Option<String> {
            part.and_then(PartRead::unavailable).map(|unavailable| unavailable.sentence.clone())
        }

        const EXAMPLES: [(&str, &str, &str); 6] = [
            (
                "CLIENT LIST",
                "NOPERM this user has no permissions to run the 'client' command or its subcommand",
                "CLIENT LIST needs a user that may run it: NOPERM this user has no permissions to run the 'client' command or its subcommand",
            ),
            (
                "CLIENT LIST",
                "NOPERM User app has no permissions to run the 'client|list' command",
                "CLIENT LIST needs a user that may run it: NOPERM User app has no permissions to run the 'client|list' command",
            ),
            (
                "CONFIG GET",
                "ERR unknown command 'CONFIG', with args beginning with: 'GET' '*'",
                "This server does not allow CONFIG GET: ERR unknown command 'CONFIG', with args beginning with: 'GET' '*'",
            ),
            (
                "MEMORY DOCTOR",
                "ERR Unknown subcommand or wrong number of arguments for 'DOCTOR'. Try MEMORY HELP.",
                "This server does not allow MEMORY DOCTOR: ERR Unknown subcommand or wrong number of arguments for 'DOCTOR'. Try MEMORY HELP.",
            ),
            (
                "INFO",
                "LOADING Redis is loading the dataset in memory",
                "The server is loading its data and does not answer INFO yet: LOADING Redis is loading the dataset in memory",
            ),
            ("SLOWLOG GET", "ERR something else", "ERR something else"),
        ];

        fn reads(section: ServerSection, reason: ReadReason, input: &ReadsInput) -> Vec<String> {
            reads_of(section, reason, input).into_iter().map(|each| each.read.as_str().to_owned()).collect()
        }

        #[test]
        fn s_answered_s_gives_its_sentence() {
            for (command, reply, sentence) in EXAMPLES {
                assert_eq!(unavailable_sentence(command, reply).sentence, sentence);
            }
        }

        #[test]
        fn noperm_is_not_allowed_and_not_there_are_not_tried_again_by_themselves_loading_and_others_are() {
            let kind = |command, reply| {
                let unavailable = unavailable_sentence(command, reply);
                (unavailable.kind, unavailable.retries)
            };
            assert_eq!(kind("CLIENT LIST", "NOPERM no"), (UnavailableKind::NotAllowed, false));
            assert_eq!(kind("CONFIG GET", "ERR unknown command"), (UnavailableKind::NotThere, false));
            assert_eq!(kind("INFO", "LOADING wait"), (UnavailableKind::Loading, true));
            assert_eq!(kind("SLOWLOG GET", "ERR other"), (UnavailableKind::Other, true));
        }

        #[test]
        fn after_a_noperm_for_client_list_the_automatic_refresh_does_not_send_it_refresh_and_choosing_the_section_do() {
            let clients = part_of("CLIENT LIST", Some(&failed("NOPERM no")), |_| Json::Null);
            assert!(!is_read_by_auto_refresh(Some(&clients)));
            let input = ReadsInput {
                connection: cache_local().saved.id,
                own: None,
                last: BTreeMap::from([(ServerPart::Clients, clients)]),
            };
            assert!(reads(ServerSection::Clients, ReadReason::Auto, &input).is_empty());
            assert_eq!(reads(ServerSection::Clients, ReadReason::Refresh, &input), ["server.read-clients"]);
            assert_eq!(reads(ServerSection::Clients, ReadReason::Chosen, &input), ["server.read-clients"]);
        }

        #[test]
        fn after_a_loading_for_info_the_automatic_refresh_sends_info_again() {
            let info = part_of("INFO", Some(&failed("LOADING Redis is loading the dataset in memory")), |_| Json::Null);
            let input = ReadsInput {
                connection: cache_local().saved.id,
                own: None,
                last: BTreeMap::from([(ServerPart::Info, info)]),
            };
            assert_eq!(reads(ServerSection::Overview, ReadReason::Auto, &input), ["server.read-info"]);
        }

        #[test]
        fn a_user_allowed_info_and_nothing_else_sees_overview_and_replication_whole_and_the_sentence_in_the_four_others()
         {
            let denied =
                |command: &str| failed(&format!("NOPERM User app has no permissions to run the '{command}' command"));
            let overview = read_info::parse_part(&[recorded_text("redis-7.4-server-info.txt")]);
            let replication = read_info::parse_part(&[recorded_text("redis-7.4-server-info-replication.txt")]);
            assert!(overview.value().is_some());
            assert!(replication.value().is_some());
            let clients = read_clients::parse_part(&[denied("client|list")], &Json::Null);
            let slow_log =
                read_slow_log::parse_read(&[denied("slowlog|get"), denied("slowlog|len")], &Json::Null).entries;
            let memory = read_memory::parse_read(&[denied("memory|stats")], &Json::Null).stats;
            let config = read_config::parse_part(&[denied("config|get")]);
            let sentences = [
                sentence_of(Some(&clients)),
                sentence_of(slow_log.as_ref()),
                sentence_of(Some(&memory)),
                sentence_of(Some(&config)),
            ]
            .map(|sentence| sentence.unwrap_or_default().split(':').next().unwrap_or_default().to_owned());
            assert_eq!(
                sentences,
                [
                    "CLIENT LIST needs a user that may run it",
                    "SLOWLOG GET needs a user that may run it",
                    "MEMORY STATS needs a user that may run it",
                    "CONFIG GET needs a user that may run it",
                ]
            );
        }
    }
}
