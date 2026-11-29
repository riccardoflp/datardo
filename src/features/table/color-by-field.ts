/**
 * Feature: table.color-by-field
 *
 * Adds a field rule that colors the table by the values of one field, with no condition to write: **Color by this
 * field** in the menu of a column header, **Add rule…** › **By field…** in the Formatting view, and Go to on the column
 * of the selected cell. Nothing is asked: the window shows the new rule open in the Formatting view, proposed by
 * {@link newFieldRule}, and starts this feature once the rule has a field, which saves it last in the collection's
 * rules. Nothing is written to a deployment, so it works on a view, through a read-only connection and in
 * **Aggregate**.
 */
import { isFieldRule, type FieldRule, type FormatRule, type FormatRuleId } from '../../shared/formatting-rules';
import { fieldOnPage } from './format-field';
import { text } from './text';
import { type Document } from './types';

/** Why the field of a field rule is refused: empty, or starting with `$` (`/field`); none when it can be used. */
export function fieldRuleProblem(field: string): string | undefined {
  const trimmed = field.trim();
  if (trimmed === '') {
    return text.fieldRule.fieldEmpty;
  }
  return trimmed.startsWith('$') ? text.formatting.fieldDollar : undefined;
}

/**
 * A field rule whose ends it does not have are taken from the page when the page makes it a scale, so that a value
 * keeps its color on the next page; any other rule as it is.
 */
export function withPageEnds(rule: FieldRule, documents: readonly Document[]): FieldRule {
  if (rule.field.trim() === '' || (rule.min !== undefined && rule.max !== undefined)) {
    return rule;
  }
  const page = fieldOnPage(rule, documents);
  if (page.mode !== 'scale' || page.min === undefined || page.max === undefined) {
    return rule;
  }
  return { ...rule, min: rule.min ?? page.min, max: rule.max ?? page.max };
}

/**
 * The new field rule the Formatting view opens: `auto`, for the field given (empty with **By field…**); the first
 * field rule of the collection's rules colors the row, the next ones their cell; a scale takes its ends from the page.
 */
export function newFieldRule(
  id: FormatRuleId,
  rules: readonly FormatRule[],
  field: string,
  documents: readonly Document[],
): FieldRule {
  const target = rules.some(isFieldRule) ? 'cell' : 'row';
  return withPageEnds({ id, kind: 'field', field, target, mode: 'auto' }, documents);
}
