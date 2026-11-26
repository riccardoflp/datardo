//! Ported from `src/features/structure/model/memory.ts`
//! What the tab of a structure comparison keeps (`structure.show`, `tab.restore`): the two sides as the page shows them
//! (after **⇄** too), **Only differences** or **All**, the chip pressed, the folded groups and **Include drops in the
//! script**, as the text the tab's memory holds (`TabMemory.choices`). The page starts `structure.show` with
//! `{ keep: { tab, choices } }` when they change: the app step `structure.keep` changes the tab's title and memory, an
//! Operation with an app step as D57 says of what Datardo remembers.

use crate::nav::types::{app_plan, app_step};
use crate::structure::text::show;
use crate::structure::types::{DIFFERENCE_KINDS, DifferenceKind, StructureSide};
use datardo_shared::feature::{Context, Outcome, run};
use datardo_shared::js::json_text;
use datardo_shared::json::{Json, to_json};
use datardo_shared::state::record::Record;
use datardo_shared::state::tabs::TabShows;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The app action that keeps the sides and the choices of a structure comparison with its tab.
pub const KEEP_ACTION: &str = "structure.keep";

/// The right side as the page keeps it: its connection and its database, each once chosen.
#[derive(Clone, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub struct KeptRight {
    /// The connection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection: Option<String>,
    /// The database.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub database: Option<String>,
}

/// What the page keeps with its tab.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeptStructure {
    /// The left side.
    pub left: StructureSide,
    /// The right side, as far as it is chosen.
    pub right: KeptRight,
    /// **All** rather than **Only differences**.
    pub show_all: bool,
    /// The chip pressed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chip: Option<DifferenceKind>,
    /// The folded groups.
    pub folded: Vec<String>,
    /// **Include drops in the script**.
    pub drops: bool,
}

fn kind_name(kind: DifferenceKind) -> &'static str {
    match kind {
        DifferenceKind::Same => "same",
        DifferenceKind::Different => "different",
        DifferenceKind::OnlyLeft => "only-left",
        DifferenceKind::OnlyRight => "only-right",
    }
}

fn optional(record: &mut Record<String>, key: &str, value: Option<&String>) {
    if let Some(value) = value {
        record.insert(key, value.clone());
    }
}

/// The comparison as the tab's memory keeps it; the folded groups as a JSON list.
#[must_use]
pub fn choices_of(kept: &KeptStructure) -> Record<String> {
    let mut choices = Record::new();
    choices.insert("left.connection", kept.left.connection.clone());
    choices.insert("left.database", kept.left.database.clone());
    optional(&mut choices, "right.connection", kept.right.connection.as_ref());
    optional(&mut choices, "right.database", kept.right.database.as_ref());
    choices.insert("showAll", kept.show_all.to_string());
    if let Some(chip) = kept.chip {
        choices.insert("chip", kind_name(chip).to_owned());
    }
    choices.insert("folded", json_text(&to_json(&kept.folded)));
    choices.insert("drops", kept.drops.to_string());
    choices
}

fn folded_of(value: Option<&String>) -> Vec<String> {
    // A memory written by hand that is not a list folds nothing.
    match serde_json::from_str::<Json>(value.map_or("[]", String::as_str)) {
        Ok(Json::Array(items)) => items.iter().filter_map(Json::as_str).map(str::to_owned).collect(),
        _ => Vec::new(),
    }
}

fn chip_of(value: Option<&String>) -> Option<DifferenceKind> {
    let value = value?;
    DIFFERENCE_KINDS.into_iter().find(|kind| kind_name(*kind) == value)
}

/// The structure comparison a tab keeps: what its memory says, else the database it was opened on.
#[must_use]
pub fn kept_of(shows: &TabShows, choices: Option<&Record<String>>) -> Option<KeptStructure> {
    let TabShows::Page { connection: tab_connection, database: Some(tab_database), .. } = shows else {
        return None;
    };
    let empty = Record::new();
    let kept = choices.unwrap_or(&empty);
    let left = match (kept.get("left.connection"), kept.get("left.database")) {
        (Some(connection), Some(database)) => {
            StructureSide { connection: connection.clone(), database: database.clone() }
        }
        _ => StructureSide { connection: tab_connection.as_str().to_owned(), database: tab_database.clone() },
    };
    Some(KeptStructure {
        left,
        right: KeptRight {
            connection: kept.get("right.connection").cloned(),
            database: kept.get("right.database").cloned(),
        },
        show_all: kept.get("showAll").is_some_and(|value| value == "true"),
        chip: chip_of(kept.get("chip")),
        folded: folded_of(kept.get("folded")),
        drops: kept.get("drops").is_some_and(|value| value == "true"),
    })
}

fn choices_record(value: Option<&Json>) -> Option<Record<String>> {
    let object = value?.as_object()?;
    Some(object.iter().filter_map(|(key, each)| each.as_str().map(|text| (key.clone(), text.to_owned()))).collect())
}

/// The plan that keeps what the page shows with its tab; nothing when the tab is gone.
#[must_use]
pub fn keep_plan(context: &Context, keep: &Json) -> Outcome {
    let fields = keep.as_object();
    let wanted = fields.and_then(|fields| fields.get("tab")).and_then(Json::as_str);
    let tab = context.state.tabs.tabs.iter().find(|each| wanted == Some(each.id.as_str()));
    let choices = choices_record(fields.and_then(|fields| fields.get("choices")));
    let kept = match (tab, &choices) {
        (Some(tab), Some(choices)) => kept_of(&tab.shows, Some(choices)).map(|kept| (tab, kept)),
        _ => None,
    };
    let Some((tab, kept)) = kept else {
        return run(app_plan(show::KEEP_PLAN, Vec::new(), Vec::new()));
    };
    let title = show::title(&kept.left.database, kept.right.database.as_deref());
    let step = app_step(
        &show::keep_step(&title),
        KEEP_ACTION,
        json!({ "tab": tab.id, "title": title, "choices": choices_of(&kept) }),
    );
    run(app_plan(show::KEEP_PLAN, vec![step], Vec::new()))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use crate::structure::testing::{context_with, dev_shop, plan_of};
    use datardo_shared::feature::first_answers;
    use datardo_shared::ids::{ConnectionId, TabId};
    use datardo_shared::state::tabs::Tab;
    use std::sync::Arc;

    fn shows() -> TabShows {
        TabShows::Page {
            connection: ConnectionId::from("c-dev"),
            title: "Structure: shop".to_owned(),
            page: "structure".to_owned(),
            database: Some("shop".to_owned()),
            of: None,
        }
    }

    fn kept() -> KeptStructure {
        KeptStructure {
            left: dev_shop(),
            right: KeptRight { connection: Some("c-prod".to_owned()), database: Some("shop_staging".to_owned()) },
            show_all: true,
            chip: Some(DifferenceKind::OnlyLeft),
            folded: vec!["orders".to_owned(), "users".to_owned()],
            drops: true,
        }
    }

    fn with_tab(mut context: Context) -> Context {
        let tab = Tab {
            id: TabId::from("tab-3"),
            shows: shows(),
            section: None,
            memory: None,
            last_active: 0.0,
            loaded: true,
            unsaved: None,
            draft: None,
        };
        let mut state = (*context.state).clone();
        state.tabs.tabs = vec![tab];
        context.state = Arc::new(state);
        context
    }

    mod structure_show {
        use super::*;

        #[test]
        fn keeps_the_two_sides_all_the_chip_the_folded_groups_and_include_drops_with_the_tab_and_reads_them_back() {
            let choices = choices_of(&kept());
            assert_eq!(choices.get("right.database").map(String::as_str), Some("shop_staging"));
            assert_eq!(choices.get("folded").map(String::as_str), Some(r#"["orders","users"]"#));
            assert_eq!(choices.get("drops").map(String::as_str), Some("true"));
            assert_eq!(kept_of(&shows(), Some(&choices)), Some(kept()));
            assert_eq!(
                kept_of(&shows(), None),
                Some(KeptStructure {
                    left: dev_shop(),
                    right: KeptRight::default(),
                    show_all: false,
                    chip: None,
                    folded: Vec::new(),
                    drops: false,
                })
            );
            let not_a_list = Record::new().with("folded", "not a list".to_owned());
            assert_eq!(kept_of(&shows(), Some(&not_a_list)).map(|kept| kept.folded), Some(Vec::new()));
            assert_eq!(
                to_json(&choices),
                json!({
                    "left.connection": "c-dev",
                    "left.database": "shop",
                    "right.connection": "c-prod",
                    "right.database": "shop_staging",
                    "showAll": "true",
                    "chip": "only-left",
                    "folded": "[\"orders\",\"users\"]",
                    "drops": "true",
                })
            );
        }

        #[test]
        fn changes_the_title_of_the_tab_to_structure_shop_shop_staging_and_keeps_its_choices_with_it() {
            let context = with_tab(context_with("structure.show", None));
            let choices = choices_of(&kept());
            let answers = first_answers(json!({ "keep": { "tab": "tab-3", "choices": choices } }));
            let outcome = crate::structure::show::plan(&context, &answers).unwrap();
            let planned = plan_of(&outcome);
            assert_eq!(
                to_json(&planned.steps),
                json!([{
                    "kind": "app",
                    "text": "keep the sides and choices of Structure: shop ↔ shop_staging with its tab",
                    "action": "structure.keep",
                    "args": { "tab": "tab-3", "title": "Structure: shop ↔ shop_staging", "choices": choices },
                }])
            );
            let gone = keep_plan(&context, &json!({ "tab": "tab-9", "choices": choices }));
            assert!(plan_of(&gone).steps.is_empty());
        }
    }
}
