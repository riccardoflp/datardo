//! Ported from `src/features/table/commands.ts`
//! The commands of the table area, each on the Commands line of its card (R2.3), with the title Go to shows. The keys
//! of the table (`F5`, `Ctrl+A`, `Ctrl+C`, `Esc`) belong to the table while it has the focus, so none is bound here.

use super::text;
use crate::command::{Command, command};

/// The commands of this area, in the order Go to lists them.
#[must_use]
pub fn commands() -> Vec<Command> {
    vec![
        command("table.show", text::commands::SHOW, None),
        command("table.refresh", text::commands::REFRESH, None),
        command("table.columns", text::commands::COLUMNS, None),
        command("table.expand", text::commands::EXPAND, None),
        command("table.expand:all-levels", text::commands::EXPAND_ALL, None),
        command("table.collapse", text::commands::COLLAPSE, None),
        command("table.arrange-columns:hide", text::commands::HIDE, None),
        command("table.arrange-columns:show-all", text::commands::SHOW_ALL, None),
        command("table.arrange-columns:pin", text::commands::PIN, None),
        command("table.arrange-columns:unpin", text::commands::UNPIN, None),
        command("table.arrange-columns:move-left", text::commands::MOVE_LEFT, None),
        command("table.arrange-columns:move-right", text::commands::MOVE_RIGHT, None),
        command("table.arrange-columns:reset-width", text::commands::RESET_WIDTH, None),
        command("table.arrange-columns:reset", text::commands::RESET, None),
        command("table.sort", text::commands::SORT, None),
        command("table.paging:next", text::commands::NEXT, None),
        command("table.paging:previous", text::commands::PREVIOUS, None),
        command("table.paging:first", text::commands::FIRST, None),
        command("table.selection:all", text::commands::SELECT_ALL, None),
        command("table.selection:clear", text::commands::CLEAR_SELECTION, None),
        command("table.copy-as", text::commands::COPY_AS, None),
        command("table.copy-as:mongosh", text::commands::COPY_AS_MONGOSH, None),
        command("table.copy-as:extended-json", text::commands::COPY_AS_EXTENDED_JSON, None),
        command("table.copy-as:json-lines", text::commands::COPY_AS_JSON_LINES, None),
        command("table.copy-as:json", text::commands::COPY_AS_JSON, None),
        command("table.copy-as:yaml", text::commands::COPY_AS_YAML, None),
        command("table.copy-as:insert-command", text::commands::COPY_AS_INSERT, None),
        command("table.copy-as:csv", text::commands::COPY_AS_CSV, None),
        command("table.copy-value", text::commands::COPY_VALUE, None),
        command("table.copy-path", text::commands::COPY_PATH, None),
        command("table.add-format-rule", text::formatting::COMMAND_ADD, None),
        command("table.add-format-rule:cells", text::formatting::FORMAT_CELLS, None),
        command("table.toggle-formatting", text::formatting::HIDE, None),
        command("table.color-by-field", text::field_rule::COLOR_BY_FIELD, None),
        command("table.export-formatting", text::export_file::ENTRY, None),
        command("table.import-formatting", text::import_file::ENTRY, None),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_the_commands_of_the_table_with_their_titles_and_no_key() {
        let listed = commands();
        assert_eq!(listed.len(), 36);
        assert!(listed.iter().all(|each| each.key.is_none()));
        let titled = |id: &str| listed.iter().find(|each| each.id == id).map(|each| each.title.clone());
        assert_eq!(titled("table.copy-value").as_deref(), Some("Copy value"));
        assert_eq!(titled("table.toggle-formatting").as_deref(), Some("Hide formatting"));
        assert_eq!(titled("table.import-formatting").as_deref(), Some("Import formatting…"));
    }

    // From `test/unit/table/table-commands.test.ts`.
    mod table_show_commands_in_go_to {
        use crate::palette::run_command::offered_commands;
        use crate::palette::testing::{PaletteHarness, local, orders, registered_commands};
        use datardo_shared::feature::Platform;
        use datardo_shared::state::AppState;

        fn table_ids(state: &AppState) -> Vec<String> {
            offered_commands(&registered_commands(), state, Platform::Windows)
                .into_iter()
                .map(|entry| entry.id)
                .filter(|id| id.starts_with("table."))
                .collect()
        }

        #[test]
        fn lists_none_with_no_tab_open_even_with_a_connection_current() {
            let mut h = PaletteHarness::new();
            assert_eq!(table_ids(&h.tabs.state), Vec::<String>::new());
            h.connect(&local().saved.id);
            h.make_current(&local().saved.id);
            assert_eq!(table_ids(&h.tabs.state), Vec::<String>::new());
        }

        #[test]
        fn lists_those_of_the_table_on_a_collection_tab_selection_copies_and_columns() {
            let mut h = PaletteHarness::new();
            h.connect(&local().saved.id);
            h.open(&orders());
            let ids = table_ids(&h.tabs.state);
            for id in [
                "table.refresh",
                "table.columns",
                "table.selection:all",
                "table.selection:clear",
                "table.copy-as:json",
                "table.copy-value",
                "table.arrange-columns:hide",
            ] {
                assert!(ids.iter().any(|each| each == id), "{id} is not offered");
            }
        }
    }
}
