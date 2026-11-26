//! Ported from `src/features/saved-query/file-path.ts`
//! Feature: saved-query.file-path. The path of a new file inside the queries folder,
//! `<database>/<collection>/<file>.json`, from the database, the collection and the name of the query, as Mongoster
//! writes it, so that one folder serves both. The same names give the same path on every system, and no path leaves
//! the queries folder.

use datardo_shared::js::slug_of_character;
use std::collections::HashSet;

/// How many characters of the name a file name keeps (Mongoster's).
pub const FILE_NAME_LENGTH: usize = 60;

/// The file name of a query whose name leaves nothing.
const FALLBACK_NAME: &str = "query";

/// The file name of a query, without `.json`: the name decomposed (NFKD) without its combining marks, in lower case,
/// each run of characters other than `a` to `z` and `0` to `9` written `-`, without `-` at its ends, cut to 60
/// characters and without a `-` left at the end; `query` when nothing is left.
#[must_use]
pub fn query_file_base(name: &str) -> String {
    let mut slug = String::with_capacity(name.len());
    for character in name.chars().map(slug_of_character).collect::<String>().chars() {
        if character != '-' || !slug.ends_with('-') {
            slug.push(character);
        }
    }
    // Every character left is ASCII: a byte is a character.
    let trimmed = slug.trim_matches('-');
    let cut = trimmed.get(..FILE_NAME_LENGTH.min(trimmed.len())).unwrap_or(trimmed).trim_end_matches('-');
    if cut.is_empty() { FALLBACK_NAME.to_owned() } else { cut.to_owned() }
}

/// The file name of a query: [`query_file_base`] and `.json`.
#[must_use]
pub fn query_file_name(name: &str) -> String {
    format!("{}.json", query_file_base(name))
}

/// `/^(con|prn|aux|nul|com\d|lpt\d)(\..*)?$/iu`.
fn is_reserved_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let rest = ["con", "prn", "aux", "nul"].iter().find_map(|word| lower.strip_prefix(word)).or_else(|| {
        ["com", "lpt"].iter().find_map(|word| {
            let after = lower.strip_prefix(word)?;
            after.strip_prefix(|digit: char| digit.is_ascii_digit())
        })
    });
    rest.is_some_and(|rest| {
        rest.is_empty()
            || rest.strip_prefix('.').is_some_and(|rest| !rest.contains(['\n', '\r', '\u{2028}', '\u{2029}']))
    })
}

/// A database or collection name as a folder name every system accepts: each of `< > : " / \ | ? *` and the control
/// characters written `_`, the dots and spaces at its end written one `_`, `_` put before a name Windows reserves, and
/// `_` for an empty name.
#[must_use]
pub fn folder_name(name: &str) -> String {
    let replaced: String = name
        .chars()
        .map(|character| {
            if matches!(character, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') || character <= '\u{1f}' {
                '_'
            } else {
                character
            }
        })
        .collect();
    let kept = replaced.trim_end_matches(['.', ' ']);
    let safe = if kept.len() == replaced.len() { replaced.clone() } else { format!("{kept}_") };
    if safe.is_empty() {
        return "_".to_owned();
    }
    if is_reserved_name(&safe) { format!("_{safe}") } else { safe }
}

fn taken_set(taken: &[String]) -> HashSet<String> {
    taken.iter().map(|path| path.to_lowercase()).collect()
}

/// Whether a path is among those taken, ignoring case, so that the same path is chosen on every system.
fn is_taken(path: &str, taken: &HashSet<String>) -> bool {
    taken.contains(&path.to_lowercase())
}

fn numbered(base: &str, number: u64) -> String {
    if number == 1 { base.to_owned() } else { format!("{base}-{number}") }
}

/// Feature: saved-query.file-path — where a new query goes, relative to the queries folder:
/// `database/collection/name.json`, with `-2`, `-3`… when `taken`, the paths of the files on disk (relative, with
/// `/`), already has it.
#[must_use]
pub fn query_file_path(database: &str, collection: &str, name: &str, taken: &[String]) -> String {
    let folder = format!("{}/{}", folder_name(database), folder_name(collection));
    let base = query_file_base(name);
    let paths = taken_set(taken);
    (1..)
        .map(|number| format!("{folder}/{}.json", numbered(&base, number)))
        .find(|candidate| !is_taken(candidate, &paths))
        .unwrap_or_default()
}

/// The path a file takes when its query is renamed (`saved-query.rename`): in its own folder, with the file name of
/// the new name, `-2`, `-3`… when another file has it; the path it has when that is already the one it would take.
#[must_use]
pub fn renamed_file_path(file: &str, name: &str, taken: &[String]) -> String {
    let folder = file.rfind('/').map_or("", |slash| &file[..=slash]);
    let base = query_file_base(name);
    let paths = taken_set(taken);
    let own = file.to_lowercase();
    for number in 1.. {
        let candidate = format!("{folder}{}.json", numbered(&base, number));
        if candidate.to_lowercase() == own {
            return file.to_owned();
        }
        if !is_taken(&candidate, &paths) {
            return candidate;
        }
    }
    file.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(taken: &[&str]) -> Vec<String> {
        taken.iter().map(|path| (*path).to_owned()).collect()
    }

    mod saved_query_file_path {
        use super::*;

        #[test]
        fn gives_the_seven_worked_examples_exactly_their_paths() {
            assert_eq!(query_file_path("shop", "orders", "Paid this month", &[]), "shop/orders/paid-this-month.json");
            assert_eq!(
                query_file_path("shop", "orders", "Paid this month", &paths(&["shop/orders/paid-this-month.json"])),
                "shop/orders/paid-this-month-2.json"
            );
            assert_eq!(
                query_file_path("shop", "orders", "Città più attive!", &[]),
                "shop/orders/citta-piu-attive.json"
            );
            assert_eq!(query_file_path("shop", "orders", "Top 10 — by total", &[]), "shop/orders/top-10-by-total.json");
            assert_eq!(query_file_path("shop", "orders", "???", &[]), "shop/orders/query.json");
            assert_eq!(
                query_file_path("shop", "orders", &"A".repeat(70), &[]),
                format!("shop/orders/{}.json", "a".repeat(60))
            );
            assert_eq!(query_file_path("my:db", "a/b", "x", &[]), "my_db/a_b/x.json");
            assert_eq!(query_file_path("con", "logs 2024 ", "x", &[]), "_con/logs 2024_/x.json");
        }

        #[test]
        fn writes_the_same_path_on_every_system_a_taken_path_is_found_whatever_its_case() {
            assert_eq!(
                query_file_path("shop", "orders", "Paid", &paths(&["SHOP/Orders/PAID.JSON"])),
                "shop/orders/paid-2.json"
            );
            assert_eq!(
                query_file_path(
                    "shop",
                    "orders",
                    "Paid",
                    &paths(&["shop/orders/paid.json", "shop/orders/paid-2.json"])
                ),
                "shop/orders/paid-3.json"
            );
        }

        #[test]
        fn gives_paid_and_paid_of_the_same_collection_paid_json_and_paid_2_json() {
            let first = query_file_path("shop", "orders", "Paid!", &[]);
            assert_eq!(first, "shop/orders/paid.json");
            assert_eq!(query_file_path("shop", "orders", "paid?", &[first]), "shop/orders/paid-2.json");
        }

        #[test]
        fn never_leaves_the_queries_folder_whatever_the_names() {
            for name in ["..", ".", "../..", "/etc", "C:\\Windows", " ", "", "a\u{0}b"] {
                let path = query_file_path(name, name, name, &[]);
                let parts: Vec<&str> = path.split('/').collect();
                assert_eq!(parts.len(), 3, "{path}");
                assert!(!parts.iter().any(|part| *part == ".." || *part == "." || part.is_empty()), "{path}");
            }
            assert_eq!(folder_name(".."), "_");
            assert_eq!(folder_name(""), "_");
            assert_eq!(folder_name("aux.txt"), "_aux.txt");
            assert_eq!(folder_name("LPT1"), "_LPT1");
        }

        #[test]
        fn cuts_a_name_to_60_characters_without_a_dash_at_the_end() {
            let name = format!("{} b", "a".repeat(59));
            assert_eq!(query_file_path("shop", "orders", &name, &[]), format!("shop/orders/{}.json", "a".repeat(59)));
        }

        #[test]
        fn keeps_the_file_of_a_renamed_query_when_its_file_name_does_not_change_and_numbers_it_when_it_is_taken() {
            assert_eq!(renamed_file_path("shop/orders/paid.json", "PAID!", &[]), "shop/orders/paid.json");
            assert_eq!(
                renamed_file_path("shop/orders/paid.json", "Paid this month", &[]),
                "shop/orders/paid-this-month.json"
            );
            assert_eq!(
                renamed_file_path("shop/orders/paid.json", "Top", &paths(&["shop/orders/top.json"])),
                "shop/orders/top-2.json"
            );
            assert_eq!(renamed_file_path("misc/x.json", "Paid", &[]), "misc/paid.json");
        }
    }
}
