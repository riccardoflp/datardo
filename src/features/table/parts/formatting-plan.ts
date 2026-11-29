/**
 * What the operations of conditional formatting share (`table.add-format-rule`, `table.edit-format-rule`,
 * `table.color-by-field`, `table.edit-field-rule`, `table.move-format-rule`, `table.import-formatting`): the
 * collection a rule belongs to, the rules of a scope from the app's state, new rule ids, and the app steps that save
 * the rules of a scope (`save the formatting rules of Local / shop / orders`, `… of the database Local / shop`, `… for
 * everywhere`) or what a collection leaves out, which the main process carries out in `formatting.json`
 * (`table.save-formatting`, `table.set-formatting-off`).
 */
import { type FormatScope } from '../../../shared/formatting-rules';
import { text } from '../text';

/** The names a section's title says: the collection's database, and its connection's name. */
export interface SectionNames {
  readonly database: string;
  readonly connection: string;
}

/** The title of a section of the Formatting view: **This collection**, **Database shop**, **Connection Local**. */
export function sectionTitle(scope: FormatScope, names: SectionNames): string {
  switch (scope) {
    case 'collection':
      return text.sections.collection;
    case 'database':
      return text.sections.database(names.database);
    case 'connection':
      return text.sections.connection(names.connection);
    case 'global':
      return text.sections.global;
  }
}
