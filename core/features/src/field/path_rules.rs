//! Ported from `src/features/field/path-rules.ts`
//! Feature: field.path-rules. Decides whether a field path can be changed by a column action, and whether a new name
//! is acceptable for a rename. A name typed with spaces around it is checked without them.

use super::text::paths;
use datardo_shared::text_units::js_trim;

/// Feature: field.path-rules — why the dotted `path` cannot be changed by a column action; nothing when it can.
#[must_use]
pub fn field_path_error(path: &str) -> Option<String> {
    let trimmed = js_trim(path);
    if trimmed.is_empty() {
        return Some(paths::ENTER_NAME.to_owned());
    }
    let parts: Vec<&str> = trimmed.split('.').collect();
    if parts.iter().any(|part| part.is_empty()) {
        return Some(paths::empty_part(trimmed));
    }
    if parts.iter().any(|part| part.starts_with('$')) {
        return Some(paths::DOLLAR.to_owned());
    }
    (parts.first() == Some(&"_id")).then(|| paths::ID.to_owned())
}

/// Feature: field.path-rules — why `from` cannot be renamed to `to`; nothing when it can.
#[must_use]
pub fn rename_error(from: &str, to: &str) -> Option<String> {
    let source = js_trim(from);
    let target = js_trim(to);
    if let Some(invalid) = field_path_error(target) {
        return Some(invalid);
    }
    if target == source {
        return Some(paths::DIFFERENT.to_owned());
    }
    let below = |path: &str, parent: &str| path.strip_prefix(parent).is_some_and(|rest| rest.starts_with('.'));
    (below(target, source) || below(source, target)).then(|| paths::same_path(source, target))
}

#[cfg(test)]
mod tests {
    use super::*;

    mod field_path_rules {
        use super::*;

        #[test]
        fn finds_an_empty_part() {
            assert_eq!(
                field_path_error("a..b").as_deref(),
                Some("\"a..b\" has an empty part: write names separated by single dots")
            );
            assert_eq!(
                field_path_error("a.").as_deref(),
                Some("\"a.\" has an empty part: write names separated by single dots")
            );
        }

        #[test]
        fn refuses_a_part_that_starts_with_dollar() {
            assert_eq!(field_path_error("$a").as_deref(), Some("Field names can't start with $"));
            assert_eq!(field_path_error("a.$b").as_deref(), Some("Field names can't start with $"));
        }

        #[test]
        fn refuses_id_and_its_sub_fields() {
            assert_eq!(field_path_error("_id").as_deref(), Some("_id can't be changed"));
            assert_eq!(field_path_error("_id.x").as_deref(), Some("_id can't be changed"));
        }

        #[test]
        fn accepts_other_paths_id_below_the_top_level_included() {
            assert_eq!(field_path_error("a._id"), None);
            assert_eq!(field_path_error("address.city"), None);
        }

        #[test]
        fn asks_for_a_name_when_it_is_empty() {
            assert_eq!(field_path_error("").as_deref(), Some("Enter a field name"));
            assert_eq!(rename_error("a", "").as_deref(), Some("Enter a field name"));
        }

        #[test]
        fn asks_for_a_different_name() {
            assert_eq!(rename_error("a", "a").as_deref(), Some("Enter a different name"));
        }

        #[test]
        fn refuses_a_name_on_the_same_path() {
            assert_eq!(
                rename_error("a", "a.b").as_deref(),
                Some("a and a.b are on the same path: a field can't be moved inside itself or its parent")
            );
            assert_eq!(
                rename_error("a.b", "a").as_deref(),
                Some("a.b and a are on the same path: a field can't be moved inside itself or its parent")
            );
        }

        #[test]
        fn accepts_a_name_that_only_starts_with_the_same_letters_and_another_path() {
            assert_eq!(rename_error("a", "ab"), None);
            assert_eq!(rename_error("a.b", "c.d"), None);
        }

        #[test]
        fn checks_a_new_name_without_the_spaces_around_it() {
            assert_eq!(rename_error("name", "  fullName "), None);
            assert_eq!(rename_error("name", " name ").as_deref(), Some("Enter a different name"));
            assert_eq!(field_path_error("  ").as_deref(), Some("Enter a field name"));
        }
    }
}
