//! Ported from `src/features/relation/name-match.ts`
//! Feature: relation.name-match
//!
//! Whether the name of a field points to a collection by name, as `customerId` points to `customers`: the test that
//! lets a string or a number be looked up as a reference.

use datardo_shared::text_units::is_js_space;

fn squeezed(name: &str) -> String {
    name.chars()
        .filter(|character| *character != '_' && *character != '-' && !is_js_space(*character))
        .collect::<String>()
        .to_lowercase()
}

/// The last name of a dotted path or a namespace: `customerId` of `billing.customerId`.
#[must_use]
pub fn last_name(path: &str) -> &str {
    path.rfind('.').map_or(path, |dot| path.get(dot + 1..).unwrap_or_default())
}

/// A character as the pattern's letters `i`, `d`, `r`, `e`, `f`, `k`, `y`, `s` match it, case aside (with the flags
/// `iu`, the Kelvin sign is a `k` and the long s an `s`).
fn folded(character: char) -> char {
    match character {
        '\u{212A}' => 'k',
        '\u{017F}' => 's',
        other => other.to_ascii_lowercase(),
    }
}

/// The length in bytes of the ending `/(?:_?ids?|_?refs?|_?keys?)$/iu` finds, the longest one: 0 when there is none.
fn id_ending(name: &str) -> usize {
    let characters: Vec<(usize, char)> = name.char_indices().collect();
    let mut longest = 0;
    for word in ["id", "ref", "key"] {
        for underscore in [false, true] {
            for plural in [false, true] {
                let mut ending: Vec<char> = Vec::new();
                if underscore {
                    ending.push('_');
                }
                ending.extend(word.chars());
                if plural {
                    ending.push('s');
                }
                let Some(start) = characters.len().checked_sub(ending.len()) else {
                    continue;
                };
                let tail = characters.get(start..).unwrap_or_default();
                if tail.iter().zip(&ending).all(|((_, character), expected)| folded(*character) == *expected) {
                    let at = tail.first().map_or(name.len(), |(index, _)| *index);
                    longest = longest.max(name.len() - at);
                }
            }
        }
    }
    longest
}

/// The stem of a field's name: its ending `id`, `ids`, `ref`, `refs`, `key` or `keys` removed once, squeezed.
#[must_use]
pub fn stem(name: &str) -> String {
    squeezed(name.get(..name.len() - id_ending(name)).unwrap_or(name))
}

/// The singular of a name, squeezed: `people` is `person`, `categories` `category`, `boxes` `box`.
#[must_use]
pub fn singular(name: &str) -> String {
    let squeezed_name = squeezed(name);
    if squeezed_name == "people" {
        return "person".to_owned();
    }
    if let Some(start) = squeezed_name.strip_suffix("ies") {
        return format!("{start}y");
    }
    if ["sses", "shes", "ches", "xes", "zes"].iter().any(|ending| squeezed_name.ends_with(ending)) {
        return squeezed_name.get(..squeezed_name.len() - 2).unwrap_or_default().to_owned();
    }
    if squeezed_name.ends_with('s') && !squeezed_name.ends_with("ss") {
        return squeezed_name.get(..squeezed_name.len() - 1).unwrap_or_default().to_owned();
    }
    squeezed_name
}

/// Feature: relation.name-match — whether the field is named after the collection.
#[must_use]
pub fn names_match(field: &str, collection: &str) -> bool {
    let field_stem = stem(last_name(field));
    if field_stem.is_empty() {
        return false;
    }
    let name = last_name(collection);
    let collection_singular = singular(name);
    field_stem == collection_singular || field_stem == squeezed(name) || singular(&field_stem) == collection_singular
}

#[cfg(test)]
mod tests {
    mod relation_name_match {
        use super::super::*;

        fn last(path: &str) -> &str {
            path.rsplit('.').next().unwrap_or(path)
        }

        #[test]
        fn gives_the_stem_the_singular_and_the_match_of_each_example() {
            let examples: [(&str, &str, &str, &str, bool); 16] = [
                ("customerId", "customer", "customers", "customer", true),
                ("customer_id", "customer", "customers", "customer", true),
                ("user_ids", "user", "users", "user", true),
                ("authorRef", "author", "authors", "author", true),
                ("orderKey", "order", "orders", "order", true),
                ("categoryId", "category", "categories", "category", true),
                ("addressId", "address", "addresses", "address", true),
                ("boxId", "box", "boxes", "box", true),
                ("personId", "person", "people", "person", true),
                ("billing.customerId", "customer", "crm.customers", "customer", true),
                ("customers", "customers", "customers", "customer", true),
                ("line-item_id", "lineitem", "line_items", "lineitem", true),
                ("parentId", "parent", "categories", "category", false),
                ("id", "", "ids", "id", false),
                ("statusId", "status", "statuses", "statuse", false),
                ("paid", "pa", "pas", "pa", true),
            ];
            for (field, field_stem, collection, collection_singular, matches) in examples {
                assert_eq!(stem(last(field)), field_stem, "{field}");
                assert_eq!(singular(last(collection)), collection_singular, "{collection}");
                assert_eq!(names_match(field, collection), matches, "{field} {collection}");
            }
        }

        #[test]
        fn never_counts_the_case_customerid_matches_customers() {
            assert!(names_match("CUSTOMERID", "Customers"));
        }

        #[test]
        fn matches_customerids_and_customer_refs_with_customers() {
            assert!(names_match("customerIds", "customers"));
            assert!(names_match("customer_refs", "customers"));
        }

        #[test]
        fn gives_class_the_stem_class_which_matches_classes() {
            assert_eq!(stem("class"), "class");
            assert!(names_match("class", "classes"));
        }
    }
}
