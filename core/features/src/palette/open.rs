//! Ported from `src/features/palette/open.ts`
//! Feature: palette.open
//!
//! One field that finds the open tabs, collections, keys, pages, connections, saved queries and commands. With nothing
//! typed it lists the recent places and names the prefixes; with something typed, what `palette.sources` finds in the
//! order of `palette.rank`, then the keys of `palette.find-keys` under their own heading. Opening Go to connects
//! nothing and, until something is typed, sends nothing to a deployment.

use super::find_keys::{KeysPlace, KeysWanted, ScanEnded, ScanProgress, key_text, looked_at};
use super::rank::{MatchedLetters, rank};
use super::recent::{RecentEntry, recent_in_go_to_of};
use super::sources::{Looked, SourcesInput, sources};
use super::text;
use super::types::{Candidate, CandidateKind, OpenTarget, PaletteKnowledge, SourceName};
use crate::nav::types::{app_plan, app_step, start_args};
use datardo_shared::feature::{Answers, Context, Decided, OperationFeature, Outcome, run};
use datardo_shared::js::js_trim;
use datardo_shared::json::Json;
use datardo_shared::state::AppState;
use datardo_shared::state::tabs::TabShows;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// How wide the list is, in px, or as wide as the window allows (Datardo's choice).
pub const LIST_WIDTH: u32 = 640;

/// How many rows are in sight at most; the rest by scrolling (Datardo's choice).
pub const ROWS_IN_SIGHT: u32 = 12;

/// A part of a row's name, in bold when it matched.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct NamePart {
    /// The text.
    pub text: String,
    /// Whether it matched.
    pub bold: bool,
}

/// A row of the list.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct GoToRow {
    /// Unique in the list.
    pub id: String,
    /// Its kind.
    pub kind: CandidateKind,
    /// Its icon.
    pub icon: String,
    /// Its name.
    pub name: String,
    /// Its name in parts, the letters that matched in bold.
    pub parts: Vec<NamePart>,
    /// Its context.
    pub context: String,
    /// At the right: the word for its kind, or for a command its key.
    pub right: String,
    /// What opening it starts.
    pub opens: OpenTarget,
    /// What a screen reader says of it when it is selected: its name, its kind and its context.
    pub spoken: String,
}

/// A part of the list, under its heading.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct GoToSection {
    /// Its heading.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heading: Option<String>,
    /// Its rows.
    pub rows: Vec<GoToRow>,
}

/// **Scan all in Keys**: its label and what it opens.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct ScanAll {
    /// The label.
    pub label: String,
    /// What it opens: the keys tab of the database.
    pub opens: OpenTarget,
}

/// The keys found for the text, under their heading, with what the scan says.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeysPart {
    /// The heading.
    pub heading: String,
    /// The rows.
    pub rows: Vec<GoToRow>,
    /// What the scan says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// **Scan all in Keys**, when the scan stopped before the end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scan_all: Option<ScanAll>,
}

/// The scan of keys for the text typed, as the window follows it.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct KeysScan {
    /// Where it runs.
    pub place: KeysPlace,
    /// What it looks for.
    pub wanted: KeysWanted,
    /// How far it went.
    pub progress: ScanProgress,
    /// Why it failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The field of Go to: its label, its placeholder and the label of its list.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoToField {
    /// Its label.
    pub label: String,
    /// Its placeholder.
    pub placeholder: String,
    /// The label of its list.
    pub list_label: String,
}

/// A prefix and its source, as the line of the prefixes names them.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct PrefixSource {
    /// The prefix.
    pub prefix: String,
    /// Its source.
    pub source: String,
}

/// The line that names the prefixes, with the first-use line when there is no recent place.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub struct GoToPrefixes {
    /// The first-use line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intro: Option<String>,
    /// The prefixes.
    pub list: Vec<PrefixSource>,
}

/// What Go to shows.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct GoToView {
    /// The field.
    pub field: GoToField,
    /// The parts of the list.
    pub sections: Vec<GoToSection>,
    /// With nothing typed: the line that names the prefixes, with the first-use line when there is no recent place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefixes: Option<GoToPrefixes>,
    /// *Nothing matches "zzzz".*, or *Type part of a key's name.*
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// *Local has more than 10,000 collections. Use the tree to reach the others.*
    pub notes: Vec<String>,
    /// The keys found.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keys: Option<KeysPart>,
    /// What a screen reader is told of the list: the number of results.
    pub announcement: String,
}

/// What Go to is drawn from: what `palette.sources` looks at, the text typed and the scan of keys.
#[derive(Clone, Copy, Debug)]
pub struct GoToInput<'a> {
    /// The app's state.
    pub state: &'a AppState,
    /// What the window knows besides.
    pub knowledge: &'a PaletteKnowledge,
    /// The text typed.
    pub typed: &'a str,
    /// The scan of keys for the text.
    pub keys: Option<&'a KeysScan>,
}

fn kind_word(kind: CandidateKind) -> &'static str {
    match kind {
        CandidateKind::Tab => text::kinds::TAB,
        CandidateKind::Collection => text::kinds::COLLECTION,
        CandidateKind::View => text::kinds::VIEW,
        CandidateKind::Bucket => text::kinds::BUCKET,
        CandidateKind::Key => text::kinds::KEY,
        CandidateKind::Page => text::kinds::PAGE,
        CandidateKind::Connection => text::kinds::CONNECTION,
        CandidateKind::SavedQuery => text::kinds::SAVED_QUERY,
        CandidateKind::Command => text::kinds::COMMAND,
    }
}

/// The name in parts, the letters that matched in bold.
#[must_use]
pub fn name_parts(name: &str, bold: &[MatchedLetters]) -> Vec<NamePart> {
    let characters: Vec<char> = name.chars().collect();
    let slice = |from: usize, to: usize| -> String {
        characters.get(from.min(characters.len())..to.min(characters.len())).unwrap_or_default().iter().collect()
    };
    let mut parts = Vec::new();
    let mut at = 0;
    for run in bold {
        if run.start > at {
            parts.push(NamePart { text: slice(at, run.start), bold: false });
        }
        if run.start + run.length > at {
            parts.push(NamePart { text: slice(at.max(run.start), run.start + run.length), bold: true });
            at = run.start + run.length;
        }
    }
    if at < characters.len() {
        parts.push(NamePart { text: slice(at, characters.len()), bold: false });
    }
    parts
}

fn row_of(candidate: &Candidate, bold: &[MatchedLetters]) -> GoToRow {
    let word = kind_word(candidate.kind);
    GoToRow {
        id: candidate.id.clone(),
        kind: candidate.kind,
        icon: candidate.icon.clone(),
        name: candidate.name.clone(),
        parts: name_parts(&candidate.name, bold),
        context: candidate.context.clone(),
        right: if candidate.kind == CandidateKind::Command {
            candidate.key.clone().unwrap_or_default()
        } else {
            word.to_owned()
        },
        opens: candidate.opens.clone(),
        spoken: [candidate.name.as_str(), word, candidate.context.as_str()]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(", "),
    }
}

fn recent_kind(shows: &TabShows) -> CandidateKind {
    match shows {
        TabShows::Collection { view, .. } => {
            if *view == Some(true) {
                CandidateKind::View
            } else {
                CandidateKind::Collection
            }
        }
        TabShows::Keys { .. } | TabShows::Key { .. } => CandidateKind::Key,
        TabShows::App { .. }
        | TabShows::Document { .. }
        | TabShows::Page { .. }
        | TabShows::Playground { .. }
        | TabShows::Console { .. } => CandidateKind::Page,
    }
}

fn recent_row(entry: RecentEntry) -> GoToRow {
    let kind = recent_kind(&entry.place.shows);
    GoToRow {
        id: format!("recent:{}", entry.key),
        kind,
        icon: entry.icon,
        name: entry.title.clone(),
        parts: vec![NamePart { text: entry.title.clone(), bold: false }],
        spoken: [entry.title.as_str(), kind_word(kind), entry.context.as_str()].join(", "),
        context: entry.context,
        right: kind_word(kind).to_owned(),
        opens: OpenTarget::Show { shows: entry.place.shows, section: entry.place.section },
    }
}

fn field() -> GoToField {
    GoToField {
        label: text::field::LABEL.to_owned(),
        placeholder: text::field::PLACEHOLDER.to_owned(),
        list_label: text::field::LIST.to_owned(),
    }
}

fn nothing_typed(state: &AppState) -> GoToView {
    let recent: Vec<GoToRow> = recent_in_go_to_of(state).into_iter().map(recent_row).collect();
    let list = text::PREFIXES
        .iter()
        .map(|(prefix, source)| PrefixSource { prefix: (*prefix).to_owned(), source: (*source).to_owned() })
        .collect();
    let count = recent.len();
    GoToView {
        field: field(),
        prefixes: Some(GoToPrefixes { intro: (count == 0).then(|| text::FIRST_USE.to_owned()), list }),
        sections: if count == 0 {
            Vec::new()
        } else {
            vec![GoToSection { heading: Some(text::headings::RECENT.to_owned()), rows: recent }]
        },
        message: None,
        notes: Vec::new(),
        keys: None,
        #[allow(clippy::cast_precision_loss)]
        announcement: text::results(count as f64),
    }
}

/// The keys found, ordered by `palette.rank`, with what the scan says under them.
#[must_use]
pub fn keys_part(scan: &KeysScan) -> KeysPart {
    let database = format!("db{}", scan.place.database);
    let candidates: Vec<Candidate> = scan
        .progress
        .keys
        .iter()
        .enumerate()
        .map(|(index, name)| {
            let shown = key_text(name.as_slice());
            Candidate {
                id: format!("keys:{index}:{shown}"),
                source: SourceName::Keys,
                kind: CandidateKind::Key,
                name: shown.clone(),
                context: format!("{} / {database}", scan.place.name),
                icon: "symbol-key".to_owned(),
                opens: OpenTarget::Show {
                    shows: TabShows::Key {
                        connection: scan.place.connection.clone(),
                        database: scan.place.database,
                        key: shown,
                        key_hex: None,
                        separator: ":".to_owned(),
                    },
                    section: None,
                },
                same_key: None,
                key: None,
                open: false,
                recent: false,
                current: true,
            }
        })
        .collect();
    let terms: Vec<String> = scan.wanted.typed.split(' ').filter(|term| !term.is_empty()).map(str::to_owned).collect();
    let ranked = rank(&terms, &candidates);
    let rows: Vec<GoToRow> = if ranked.len() == candidates.len() {
        ranked.iter().map(|each| row_of(&each.candidate, &each.bold)).collect()
    } else {
        candidates.iter().map(|each| row_of(each, &[])).collect()
    };
    let heading = text::headings::keys_of(&scan.place.name, &database);
    if let Some(error) = &scan.error {
        return KeysPart { heading, rows: Vec::new(), status: Some(text::keys::failed(error)), scan_all: None };
    }
    match scan.progress.ended {
        None => KeysPart { heading, rows, status: Some(text::keys::LOOKING.to_owned()), scan_all: None },
        Some(ScanEnded::Whole) => {
            let status = rows.is_empty().then(|| text::keys::none(&database, &scan.wanted.typed));
            KeysPart { heading, rows, status, scan_all: None }
        }
        Some(ScanEnded::Stopped) => KeysPart {
            heading,
            rows,
            status: Some(text::keys::stopped(&looked_at(&scan.progress), &database)),
            scan_all: Some(ScanAll {
                label: text::keys::SCAN_ALL.to_owned(),
                opens: OpenTarget::Show {
                    shows: TabShows::Keys {
                        connection: scan.place.connection.clone(),
                        database: scan.place.database,
                        namespace: None,
                        separator: ":".to_owned(),
                    },
                    section: None,
                },
            }),
        },
    }
}

/// What Go to shows for the text typed.
#[must_use]
pub fn view(input: GoToInput<'_>) -> GoToView {
    let looked = sources(input.typed, SourcesInput { state: input.state, knowledge: input.knowledge });
    let Looked::Look { sources: looked_in, terms, candidates, whole } = looked else {
        return nothing_typed(input.state);
    };
    let rows: Vec<GoToRow> = if whole {
        candidates.iter().map(|candidate| row_of(candidate, &[])).collect()
    } else {
        rank(&terms, &candidates).iter().map(|each| row_of(&each.candidate, &each.bold)).collect()
    };
    let keys_only = looked_in == [SourceName::Keys];
    let keys = input.keys.map(keys_part);
    let notes = if looked_in.contains(&SourceName::Collections) {
        input
            .state
            .connections
            .saved
            .iter()
            .filter(|saved| input.knowledge.collections.get(saved.saved.id.as_str()).is_some_and(|known| known.more))
            .map(|saved| text::too_many_collections(&saved.saved.name))
            .collect()
    } else {
        Vec::new()
    };
    let message = if keys_only && terms.is_empty() {
        Some(text::TYPE_KEY_NAME.to_owned())
    } else if rows.is_empty() && !keys_only {
        Some(text::nothing_matches(js_trim(input.typed)))
    } else {
        None
    };
    let count = rows.len() + keys.as_ref().map_or(0, |keys| keys.rows.len());
    GoToView {
        field: field(),
        sections: if rows.is_empty() { Vec::new() } else { vec![GoToSection { heading: None, rows }] },
        prefixes: None,
        message,
        notes,
        keys,
        #[allow(clippy::cast_precision_loss)]
        announcement: text::results(count as f64),
    }
}

/// The prefix Go to opens with: `>` for **Show all commands**, `=` for **Show open tabs**, or `args.prefix`.
#[must_use]
pub fn prefix_asked(answers: &Answers) -> String {
    match answers.get("args").and_then(Json::as_str) {
        Some("commands") => return ">".to_owned(),
        Some("tabs") => return "=".to_owned(),
        _ => {}
    }
    start_args(answers).get("prefix").and_then(Json::as_str).unwrap_or_default().to_owned()
}

/// Opens Go to from the main process, with a prefix typed when asked: the menu bar on macOS. The window opens it by
/// itself for its own keys and controls.
///
/// # Errors
///
/// Never: it always gives a plan.
pub fn plan(_context: &Context, answers: &Answers) -> Decided<Outcome> {
    let prefix = prefix_asked(answers);
    Ok(run(app_plan(
        text::plans::OPEN,
        vec![app_step(text::steps::OPEN_GO_TO, "palette.show", json!({ "prefix": prefix }))],
        vec![],
    )))
}

/// `palette.open`: opening Go to from the main process, as the runner starts it.
pub const OPEN: OperationFeature = OperationFeature { id: "palette.open", plan };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::testing::assert_match;
    use crate::palette::find_keys::{scan_start, wanted_keys};
    use crate::palette::testing::{
        PaletteHarness, assert_written, cache_local, keys, knowledge_of, local, named, orders, staging, users,
    };
    use crate::palette::types::{CollectionNameKind, KnownCollections};
    use datardo_shared::feature::first_answers;
    use datardo_shared::js::utf16_cmp;
    use datardo_shared::json::Bytes;
    use datardo_shared::state::AppState;

    fn shown(state: &AppState, knowledge: &PaletteKnowledge, typed: &str) -> GoToView {
        view(GoToInput { state, knowledge, typed, keys: None })
    }

    fn plain(state: &AppState, typed: &str) -> GoToView {
        shown(state, &knowledge_of(state, &[]), typed)
    }

    fn rows(view: &GoToView) -> Vec<&GoToRow> {
        view.sections.iter().flat_map(|section| &section.rows).collect()
    }

    mod palette_open {
        use super::*;

        #[test]
        fn with_nothing_typed_lists_the_recent_places_under_recent_then_the_prefixes() {
            let mut h = PaletteHarness::new();
            h.open(&orders());
            h.open(&users());
            let view = plain(&h.tabs.state, "");
            assert_match(
                &view.sections,
                &json!([{ "heading": "Recent", "rows": [{ "name": "orders", "context": "Local / shop" }] }]),
            );
            let prefixes = view.prefixes.unwrap();
            let listed: Vec<String> =
                prefixes.list.iter().map(|each| format!("{} {}", each.prefix, each.source)).collect();
            assert_eq!(
                listed,
                ["> commands", "@ connections", "# collections", ": keys", "/ pages", "? saved queries", "= open tabs"]
            );
            assert_eq!(prefixes.intro, None);
        }

        #[test]
        fn with_no_recent_place_the_line_of_the_prefixes_comes_under_the_first_use_line() {
            let h = PaletteHarness::new();
            let view = plain(&h.tabs.state, "");
            assert_eq!(view.sections, []);
            assert_eq!(
                view.prefixes.and_then(|prefixes| prefixes.intro).as_deref(),
                Some("Type to find a collection, a key, a page, a connection, a saved query or a command.")
            );
        }

        #[test]
        fn ctrl_shift_p_opens_go_to_with_typed_and_every_command_listed_by_title() {
            assert_eq!(prefix_asked(&first_answers(json!("commands"))), ">");
            assert_eq!(prefix_asked(&first_answers(json!("tabs"))), "=");
            assert_eq!(prefix_asked(&first_answers(json!({ "prefix": "=" }))), "=");
            let h = PaletteHarness::new();
            let outcome = plan(&h.tabs.context("palette.open"), &first_answers(json!("commands"))).unwrap();
            assert_match(
                &outcome,
                &json!({ "kind": "run", "plan": { "steps": [{ "action": "palette.show", "args": { "prefix": ">" } }] } }),
            );
            let view = plain(&h.tabs.state, ">");
            let titles: Vec<String> = rows(&view).into_iter().map(|row| row.name.clone()).collect();
            assert!(titles.iter().any(|title| title == "Go to…"));
            let mut sorted = titles.clone();
            sorted.sort_by(|one, other| utf16_cmp(one, other));
            assert_eq!(titles, sorted);
        }

        #[test]
        fn typing_ord_lists_the_collections_whose_name_holds_ord_with_ord_in_bold_in_each_name() {
            let mut h = PaletteHarness::new();
            h.connect(&local().saved.id);
            let state = &h.tabs.state;
            let names = vec![
                named("shop", "orders", CollectionNameKind::Collection),
                named("shop", "users", CollectionNameKind::Collection),
                named("shop", "userOrders", CollectionNameKind::Collection),
            ];
            let knowledge = knowledge_of(state, &[(local().saved.id, names)]);
            let view = shown(state, &knowledge, "ord");
            let collections: Vec<&GoToRow> =
                rows(&view).into_iter().filter(|row| row.kind == CandidateKind::Collection).collect();
            let bold: Vec<String> = collections
                .iter()
                .map(|row| row.parts.iter().filter(|part| part.bold).map(|part| part.text.as_str()).collect())
                .collect();
            assert_eq!(bold, ["ord", "Ord"]);
            let named: Vec<&str> = collections.iter().map(|row| row.name.as_str()).collect();
            assert_eq!(named, ["orders", "userOrders"]);
        }

        #[test]
        fn typing_zzzz_which_nothing_matches_shows_nothing_matches_zzzz() {
            let h = PaletteHarness::new();
            let view = plain(&h.tabs.state, "zzzz");
            assert_eq!(view.message.as_deref(), Some("Nothing matches \"zzzz\"."));
            assert_eq!(view.announcement, "0 results");
        }

        #[test]
        fn a_screen_reader_is_told_for_a_row_its_name_its_kind_and_its_context() {
            let mut h = PaletteHarness::new();
            h.connect(&local().saved.id);
            let state = &h.tabs.state;
            let names = vec![named("shop", "orders", CollectionNameKind::Collection)];
            let view = shown(state, &knowledge_of(state, &[(local().saved.id, names)]), "#orders");
            assert_eq!(view.sections[0].rows[0].spoken, "orders, collection, Local / shop");
        }

        /// Datardo's own check: what Go to shows and what opening it plans are the JSON the TypeScript gives
        /// (`scripts/fixtures/palette.ts`).
        #[test]
        fn shows_and_plans_as_the_typescript_does() {
            let empty = PaletteHarness::new();
            assert_written(&plain(&empty.tabs.state, ""), "firstUse");
            assert_written(&plain(&empty.tabs.state, "zzzz"), "zzzz");

            let mut h = PaletteHarness::new();
            for connection in [local(), staging(), cache_local()] {
                h.connect(&connection.saved.id);
            }
            h.make_current(&local().saved.id);
            h.open(&orders());
            h.open(&users());
            h.open(&keys(2, None));
            h.open(&TabShows::Collection {
                connection: local().saved.id,
                database: "shop".to_owned(),
                collection: "big_orders".to_owned(),
                view: Some(true),
            });
            let state = &h.tabs.state;
            let names = vec![
                named("shop", "orders", CollectionNameKind::Collection),
                named("shop", "userOrders", CollectionNameKind::Collection),
                named("shop", "fs", CollectionNameKind::Bucket),
                named("shop", "big_orders", CollectionNameKind::View),
                named("crm", "orders", CollectionNameKind::Collection),
            ];
            let knowledge = knowledge_of(state, &[(local().saved.id, names)]);
            let mut with_more = knowledge.clone();
            with_more.collections.insert(
                staging().saved.id.as_str().to_owned(),
                KnownCollections {
                    names: vec![named("shop", "orders", CollectionNameKind::Collection)],
                    more: true,
                    at: 0.0,
                },
            );
            assert_written(&shown(state, &knowledge, ""), "recent");
            assert_written(&shown(state, &with_more, "#ord"), "ord");
            assert_written(&shown(state, &with_more, "#"), "collectionsWhole");
            assert_written(&shown(state, &knowledge, "="), "tabs");
            assert_written(&shown(state, &knowledge, "@"), "connections");
            assert_written(&shown(state, &knowledge, "/mon"), "pages");
            assert_written(&shown(state, &knowledge, ":"), "typeKeyName");

            let place = KeysPlace { connection: cache_local().saved.id, name: "Cache local".to_owned(), database: 2 };
            let names = vec![
                Bytes::from_text("session:b2"),
                Bytes::from_text("user:session"),
                Bytes(vec![0x6f, 0x72, 0x64, 0xff, 0x5c, 0x0a]),
            ];
            let scan = |ended: Option<ScanEnded>, keys: &[Bytes], error: Option<&str>| KeysScan {
                place: place.clone(),
                wanted: wanted_keys(":sess").unwrap(),
                progress: ScanProgress { calls: 5, cursor: "0".to_owned(), keys: keys.to_vec(), ended },
                error: error.map(str::to_owned),
            };
            assert_written(&keys_part(&scan(None, &names, None)), "keysLooking");
            assert_written(&keys_part(&scan(Some(ScanEnded::Whole), &names, None)), "keysWhole");
            assert_written(&keys_part(&scan(Some(ScanEnded::Whole), &[], None)), "keysNone");
            assert_written(&keys_part(&scan(Some(ScanEnded::Stopped), &names, None)), "keysStopped");
            assert_written(&keys_part(&scan(None, &names, Some("NOAUTH"))), "keysFailed");
            let stopped = scan(Some(ScanEnded::Stopped), &names, None);
            let keys_view = view(GoToInput { state, knowledge: &knowledge, typed: ":sess", keys: Some(&stopped) });
            assert_written(&keys_view, "keysView");
            assert_eq!(scan_start().calls, 0);

            let context = h.tabs.context("palette.open");
            assert_written(&plan(&context, &first_answers(json!("commands"))).unwrap(), "openCommands");
            assert_written(&plan(&context, &first_answers(json!("tabs"))).unwrap(), "openTabs");
            assert_written(&plan(&context, &first_answers(json!({ "prefix": "#" }))).unwrap(), "openPrefix");
            assert_written(&plan(&context, &first_answers(Json::Null)).unwrap(), "openNothing");
        }
    }
}
