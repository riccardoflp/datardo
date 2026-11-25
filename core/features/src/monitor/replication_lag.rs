//! Ported from `src/features/monitor/replication-lag.ts`
//! Feature: monitor.replication-lag
//!
//! Pairs what the replica set reports about each member (`replSetGetStatus`) with how it is configured
//! (`replSetGetConfig`), and says how far each is behind the primary. Ported from Mongoster's `src/replication.ts ›
//! replMembers`.

use super::parts::ejson::{
    JsonRecord, civil_from_days, date_of, first_present, json_text, number_of, record_of, serialize_optional_js_number,
    text_of,
};
use datardo_shared::json::{Json, serialize_js_number};
use serde::{Deserialize, Serialize};

/// One member of a replica set, as the Replication section shows it.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplicaMember {
    /// Its `_id`, or -1.
    #[serde(serialize_with = "serialize_js_number")]
    pub id: f64,
    /// `<host>:<port>`.
    pub name: String,
    /// `PRIMARY`, `SECONDARY`, `ARBITER`, … or `?`.
    pub state: String,
    /// Whether it is healthy.
    pub healthy: bool,
    /// Whether it is the server Datardo is connected to.
    #[serde(rename = "self")]
    pub self_: bool,
    /// How long it has been up, in seconds.
    #[serde(default, serialize_with = "serialize_optional_js_number", skip_serializing_if = "Option::is_none")]
    pub uptime: Option<f64>,
    /// When it last applied an operation, in milliseconds since 1970.
    #[serde(default, serialize_with = "serialize_optional_js_number", skip_serializing_if = "Option::is_none")]
    pub last_applied: Option<f64>,
    /// How far it is behind the primary, in seconds (glossary, "replication lag").
    #[serde(default, serialize_with = "serialize_optional_js_number", skip_serializing_if = "Option::is_none")]
    pub lag_seconds: Option<f64>,
    /// When its last heartbeat was received, in milliseconds since 1970.
    #[serde(default, serialize_with = "serialize_optional_js_number", skip_serializing_if = "Option::is_none")]
    pub last_heartbeat: Option<f64>,
    /// The round trip of its heartbeat.
    #[serde(default, serialize_with = "serialize_optional_js_number", skip_serializing_if = "Option::is_none")]
    pub ping_ms: Option<f64>,
    /// The member it syncs from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync_source: Option<String>,
    /// Its `infoMessage`, else its `lastHeartbeatMessage`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Its priority.
    #[serde(default, serialize_with = "serialize_optional_js_number", skip_serializing_if = "Option::is_none")]
    pub priority: Option<f64>,
    /// Its votes.
    #[serde(default, serialize_with = "serialize_optional_js_number", skip_serializing_if = "Option::is_none")]
    pub votes: Option<f64>,
    /// The delay on purpose, in seconds.
    #[serde(default, serialize_with = "serialize_optional_js_number", skip_serializing_if = "Option::is_none")]
    pub delay_seconds: Option<f64>,
    /// `false` when it builds no index; absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build_indexes: Option<bool>,
    /// Whether it is hidden.
    pub hidden: bool,
    /// Whether it is an arbiter.
    pub arbiter: bool,
    /// The tags, as `[name, value]`.
    pub tags: Vec<(String, String)>,
    /// The member's entry of `replSetGetStatus`, for the inspector island.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<Json>,
    /// The member's entry of `replSetGetConfig`, for the inspector island.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config: Option<Json>,
}

/// Whether an instant is in 1970: a member that never applied anything, a heartbeat never received.
fn is_never(milliseconds: Option<f64>) -> bool {
    milliseconds.is_none_or(|milliseconds| {
        #[allow(clippy::cast_possible_truncation)]
        let days = (milliseconds / 86_400_000.0).floor() as i64;
        civil_from_days(days).0 == 1970
    })
}

/// The time a member last applied an operation, when it ever did.
fn applied_of(member: Option<&JsonRecord>) -> Option<f64> {
    let member = member?;
    let time = date_of(member.get("optimeDate"));
    if is_never(time) || member.get("stateStr").and_then(Json::as_str) == Some("ARBITER") { None } else { time }
}

/// The reference time: the primary's last applied operation, else the latest among the members (rule 1).
fn reference_of(members: &[Option<&JsonRecord>]) -> Option<f64> {
    let is_primary = |member: &&Option<&JsonRecord>| {
        member.and_then(|record| record.get("stateStr")).and_then(Json::as_str) == Some("PRIMARY")
    };
    if let Some(primary) = members.iter().find(is_primary) {
        return applied_of(*primary);
    }
    members.iter().filter_map(|member| applied_of(*member)).reduce(f64::max)
}

fn tags_of(value: Option<&Json>) -> Vec<(String, String)> {
    record_of(value)
        .map(|record| {
            record
                .iter()
                .map(|(name, tag)| (name.clone(), tag.as_str().map_or_else(|| json_text(tag), str::to_owned)))
                .collect()
        })
        .unwrap_or_default()
}

/// A text that is not empty: what `text || undefined` keeps.
fn non_empty(text: Option<&str>) -> Option<&str> {
    text.filter(|text| !text.is_empty())
}

fn member_of(raw: &Json, configs: &[(f64, &JsonRecord)], reference: Option<f64>) -> ReplicaMember {
    let member = record_of(raw);
    let field = |name: &str| member.and_then(|record| record.get(name));
    let id = number_of(field("_id")).unwrap_or(-1.0);
    let config = configs.iter().rev().find(|(key, _)| *key == id).map(|(_, config)| *config);
    let config_field = |name: &str| config.and_then(|record| record.get(name));
    let applied = applied_of(member);
    let heartbeat = date_of(field("lastHeartbeat"));
    let state = text_of(field("stateStr")).unwrap_or("?").to_owned();
    let message = non_empty(text_of(field("infoMessage")))
        .or_else(|| non_empty(text_of(field("lastHeartbeatMessage"))))
        .map(str::to_owned);
    let lag_seconds = match (applied, reference) {
        (Some(applied), Some(reference)) => Some(0.0_f64.max((reference - applied) / 1000.0)),
        _ => None,
    };
    ReplicaMember {
        id,
        name: text_of(field("name")).or_else(|| text_of(config_field("host"))).unwrap_or("").to_owned(),
        healthy: number_of(field("health")) == Some(1.0),
        self_: field("self") == Some(&Json::Bool(true)),
        uptime: number_of(field("uptime")),
        last_applied: applied,
        lag_seconds,
        last_heartbeat: if is_never(heartbeat) { None } else { heartbeat },
        ping_ms: number_of(field("pingMs")),
        sync_source: non_empty(text_of(field("syncSourceHost"))).map(str::to_owned),
        message,
        priority: config.and_then(|_| number_of(config_field("priority"))),
        votes: config.and_then(|_| number_of(config_field("votes"))),
        delay_seconds: number_of(first_present(config, &["secondaryDelaySecs", "slaveDelay"])),
        build_indexes: (config_field("buildIndexes") == Some(&Json::Bool(false))).then_some(false),
        hidden: config_field("hidden") == Some(&Json::Bool(true)),
        arbiter: config_field("arbiterOnly") == Some(&Json::Bool(true)) || state == "ARBITER",
        tags: tags_of(config_field("tags")),
        status: Some(Json::Object(member.cloned().unwrap_or_default())),
        config: config.map(|config| Json::Object(config.clone())),
        state,
    }
}

/// Feature: monitor.replication-lag — one member per status member, in the status's order.
#[must_use]
pub fn members(status_members: &[Json], config_members: &[Json]) -> Vec<ReplicaMember> {
    let configs: Vec<(f64, &JsonRecord)> = config_members
        .iter()
        .filter_map(record_of)
        .map(|config| (number_of(config.get("_id")).unwrap_or(-1.0), config))
        .collect();
    let records: Vec<Option<&JsonRecord>> = status_members.iter().map(record_of).collect();
    let reference = reference_of(&records);
    status_members.iter().map(|member| member_of(member, &configs, reference)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitor::parts::ejson::js_date_parse;
    use serde_json::json;

    fn int(value: i64) -> Json {
        json!({ "$numberInt": value.to_string() })
    }

    fn date(iso: &str) -> Json {
        json!({ "$date": { "$numberLong": js_date_parse(iso).map_or_else(String::new, datardo_shared::text_units::js_number_text) } })
    }

    fn member(id: i64, state: &str, optime: &str, extra: Json) -> Json {
        let mut member = json!({
            "_id": int(id),
            "name": format!("m{id}:27017"),
            "stateStr": state,
            "health": int(1),
            "optimeDate": date(optime),
        });
        if let (Some(member), Some(extra)) = (member.as_object_mut(), extra.as_object()) {
            for (key, value) in extra {
                member.insert(key.clone(), value.clone());
            }
        }
        member
    }

    fn lags(found: &[ReplicaMember]) -> Vec<Option<f64>> {
        found.iter().map(|each| each.lag_seconds).collect()
    }

    /// Whether every field of `expected` is in the member's JSON with the same value: what `toMatchObject` checks.
    fn matches(found: Option<&ReplicaMember>, expected: &Json) -> bool {
        let found = serde_json::to_value(found).unwrap_or(Json::Null);
        expected.as_object().is_some_and(|expected| expected.iter().all(|(key, value)| found.get(key) == Some(value)))
    }

    mod monitor_replication_lag {
        use super::*;

        #[test]
        fn gives_lags_0_0_and_8_with_the_primary_at_14_00_10_and_secondaries_at_14_00_10_and_14_00_02() {
            let found = members(
                &[
                    member(0, "PRIMARY", "2026-11-17T14:00:10Z", json!({})),
                    member(1, "SECONDARY", "2026-11-17T14:00:10Z", json!({})),
                    member(2, "SECONDARY", "2026-11-17T14:00:02Z", json!({})),
                ],
                &[],
            );
            assert_eq!(lags(&found), vec![Some(0.0), Some(0.0), Some(8.0)]);
        }

        #[test]
        fn takes_the_latest_member_as_the_reference_without_a_primary_lags_0_and_6() {
            let found = members(
                &[
                    member(0, "SECONDARY", "2026-11-17T14:00:10Z", json!({})),
                    member(1, "SECONDARY", "2026-11-17T14:00:04Z", json!({})),
                ],
                &[],
            );
            assert_eq!(lags(&found), vec![Some(0.0), Some(6.0)]);
        }

        #[test]
        fn gives_an_arbiter_with_optime_date_in_1970_no_lag_and_no_last_applied() {
            let found = members(&[member(0, "ARBITER", "1970-01-01T00:00:00Z", json!({}))], &[]);
            let arbiter = found.first();
            assert_eq!(arbiter.and_then(|each| each.lag_seconds), None);
            assert_eq!(arbiter.and_then(|each| each.last_applied), None);
            assert_eq!(arbiter.map(|each| each.arbiter), Some(true));
        }

        #[test]
        fn gives_lag_0_to_a_secondary_ahead_of_the_primary_by_1_second() {
            let found = members(
                &[
                    member(0, "PRIMARY", "2026-11-17T14:00:10Z", json!({})),
                    member(1, "SECONDARY", "2026-11-17T14:00:11Z", json!({})),
                ],
                &[],
            );
            assert_eq!(found.get(1).and_then(|each| each.lag_seconds), Some(0.0));
        }

        #[test]
        fn pairs_a_status_member_with_the_configuration_member_of_its_id() {
            let found = members(
                &[member(2, "SECONDARY", "2026-11-17T14:00:00Z", json!({}))],
                &[json!({
                    "_id": int(2),
                    "priority": int(0),
                    "hidden": true,
                    "secondaryDelaySecs": int(3600),
                    "tags": { "dc": "east" },
                    "votes": int(1),
                })],
            );
            assert!(matches(
                found.first(),
                &json!({ "priority": 0, "hidden": true, "delaySeconds": 3600, "tags": [["dc", "east"]], "votes": 1 })
            ));
        }

        #[test]
        fn takes_slave_delay_600_as_a_delay_of_600_seconds_without_secondary_delay_secs() {
            let found = members(
                &[member(1, "SECONDARY", "2026-11-17T14:00:00Z", json!({}))],
                &[json!({ "_id": int(1), "slaveDelay": int(600) })],
            );
            assert_eq!(found.first().and_then(|each| each.delay_seconds), Some(600.0));
        }

        #[test]
        fn gives_a_status_member_without_a_configuration_member_its_state_and_lag_and_no_priority() {
            let found = members(
                &[member(5, "PRIMARY", "2026-11-17T14:00:00Z", json!({}))],
                &[json!({ "_id": int(1), "priority": int(1) })],
            );
            assert!(matches(found.first(), &json!({ "state": "PRIMARY", "lagSeconds": 0 })));
            assert_eq!(found.first().and_then(|each| each.priority), None);
        }

        #[test]
        fn says_healthy_for_health_1_no_heartbeat_for_1970_the_info_message_else_last_heartbeat_message() {
            let found = members(
                &[
                    member(
                        0,
                        "SECONDARY",
                        "2026-11-17T14:00:00Z",
                        json!({
                            "health": int(0),
                            "lastHeartbeat": date("1970-01-01T00:00:00Z"),
                            "lastHeartbeatMessage": "Connection refused",
                        }),
                    ),
                    member(
                        1,
                        "SECONDARY",
                        "2026-11-17T14:00:00Z",
                        json!({ "infoMessage": "syncing", "lastHeartbeatMessage": "other" }),
                    ),
                ],
                &[json!({ "_id": int(1), "buildIndexes": false })],
            );
            let (down, quiet) = (found.first(), found.get(1));
            assert!(matches(down, &json!({ "healthy": false, "message": "Connection refused" })));
            assert_eq!(down.and_then(|each| each.last_heartbeat), None);
            assert!(matches(quiet, &json!({ "healthy": true, "message": "syncing", "buildIndexes": false })));
        }

        #[test]
        fn reads_the_recorded_repl_set_get_status_and_repl_set_get_config_of_a_one_member_set() {
            let status: Json = serde_json::from_str(include_str!(
                "../../tests/fixtures/monitor/mongodb-8.2-monitor-repl-set-get-status.json"
            ))
            .unwrap_or(Json::Null);
            let config: Json = serde_json::from_str(include_str!(
                "../../tests/fixtures/monitor/mongodb-8.2-monitor-repl-set-get-config.json"
            ))
            .unwrap_or(Json::Null);
            let status_members = status.get("members").and_then(Json::as_array).cloned().unwrap_or_default();
            let config_members = config
                .get("config")
                .and_then(|config| config.get("members"))
                .and_then(Json::as_array)
                .cloned()
                .unwrap_or_default();
            let found = members(&status_members, &config_members);
            assert!(matches(
                found.first(),
                &json!({ "state": "PRIMARY", "healthy": true, "self": true, "lagSeconds": 0, "priority": 1, "votes": 1 })
            ));
        }
    }
}
