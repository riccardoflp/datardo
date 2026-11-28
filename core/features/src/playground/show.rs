//! Ported from `src/features/playground/show.ts`
//! Feature: playground.show
//!
//! The page of a playground: the script in Datardo's editor, the controls that run it, and the results of the last
//! run. Opening a playground, restoring it and making its tab active send nothing to the deployment. Ported from
//! Mongoster's `src/playground/playground.ts` (the lenses and the label of the connection) and
//! `src/playground/resultPanel.ts`.
//!
//! The window draws the page; the core keeps the text the editor sends ([`EDIT_READ`]). The **Run** buttons stand on
//! the statements of the script, which need a parser of JavaScript the core does not have (D78): the app read
//! `playground.statements` answers them (the playground's process parses the text; see [`super::statements`]).

use datardo_shared::feature::{Context, Decided, ReadFeature, ReadRequest, ReadStart, Reply};
use datardo_shared::json::Json;

/// The **Run** buttons follow the text 300 ms after the last key (Datardo's choice).
pub const STATEMENTS_DELAY_MS: u64 = 300;

/// The editor and the results each start with half of the page (Datardo's choice).
pub const EDITOR_SHARE: f64 = 0.5;

/// The read the editor sends its text through as it is typed: `{ tab, text, selection }`, kept by the core.
pub const EDIT_READ_ID: &str = "playground.show:edit";

fn edit_request(_context: &Context, args: &Json) -> Decided<ReadStart> {
    Ok(ReadStart::Request(ReadRequest::App { action: "playground.edit".to_owned(), args: args.clone() }))
}

fn answers_nothing(_replies: &[Reply], _args: &Json) -> Decided<Json> {
    Ok(Json::Null)
}

/// `playground.show:edit`: the playground's text and selection, as the editor has them; it answers nothing.
pub const EDIT_READ: ReadFeature =
    ReadFeature { id: EDIT_READ_ID, request: edit_request, parse: answers_nothing, after: None };

#[cfg(test)]
mod tests {
    mod playground_show {
        use crate::playground::testing::playground_of;
        use crate::playground::types::has_unsaved_changes;
        use datardo_shared::state::playgrounds::PlaygroundState;

        #[test]
        fn has_unsaved_changes_while_the_text_differs_from_the_text_it_opened_with() {
            assert!(!has_unsaved_changes(&playground_of("a = 1")));
            let edited = PlaygroundState { text: "a = 12".to_owned(), ..playground_of("a = 1") };
            assert!(has_unsaved_changes(&edited));
        }
    }
}
