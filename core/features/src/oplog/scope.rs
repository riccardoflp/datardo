//! Ported from `src/features/oplog/scope.ts`
//! Feature: oplog.scope. The **Databases and collections** of the connection form, one pattern per line, decide which
//! writes are published.

/// Whether a whole name matches a pattern in which `*` matches any characters and every other character is itself.
fn whole_name(pattern: &str, name: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let name: Vec<char> = name.chars().collect();
    // The positions of the pattern reached after each character of the name, as a set.
    let mut reached = vec![false; pattern.len() + 1];
    reached[0] = true;
    let close = |reached: &mut Vec<bool>| {
        for at in 0..pattern.len() {
            if reached[at] && pattern[at] == '*' {
                reached[at + 1] = true;
            }
        }
    };
    close(&mut reached);
    for character in name {
        let mut next = vec![false; pattern.len() + 1];
        for at in 0..pattern.len() {
            if !reached[at] {
                continue;
            }
            if pattern[at] == '*' {
                next[at] = true;
            } else if pattern[at] == character {
                next[at + 1] = true;
            }
        }
        close(&mut next);
        reached = next;
    }
    reached[pattern.len()]
}

fn matches(pattern: &str, database: &str, collection: &str) -> bool {
    match pattern.split_once('.') {
        None => whole_name(pattern, database),
        Some((database_pattern, collection_pattern)) => {
            whole_name(database_pattern, database) && whole_name(collection_pattern, collection)
        }
    }
}

/// Feature: oplog.scope. No pattern publishes everything; a pattern without a dot is a database, one with a dot is
/// `<database>.<collection>` split at the first dot; one matching pattern is enough.
#[must_use]
pub fn in_scope(patterns: Option<&[String]>, database: &str, collection: &str) -> bool {
    match patterns {
        None | Some([]) => true,
        Some(patterns) => patterns.iter().any(|pattern| matches(pattern, database, collection)),
    }
}
