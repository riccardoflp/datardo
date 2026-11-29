/**
 * Feature: table.edit-format-rule
 *
 * Changes the rules of a collection in the Formatting view, in place, while the table shows what each change does:
 * the name, the field whose cell is colored, the condition and the color of a rule; turning it off and on; moving it
 * among the collection's rules; removing it. Each change is one app step that saves the collection's rules. Nothing is
 * written to a deployment.
 */
import { type FormatRule, type FormatRuleId, type FormatScope } from '../../shared/formatting-rules';
import { text } from './text';

/** A change of the rules of a section, the section the rule of that id is in. */
export type ListChange =
  /** The rule of that id takes these properties: its name, its field, its condition, its color. */
  | { readonly kind: 'set'; readonly rule: FormatRule }
  | { readonly kind: 'enable'; readonly id: FormatRuleId; readonly enabled: boolean }
  /** Moves the rule to the place `to` of the list, from 0. */
  | { readonly kind: 'move'; readonly id: FormatRuleId; readonly to: number }
  /** One place up or down: **Move up**, **Move down**, `Alt+Up`, `Alt+Down`. */
  | { readonly kind: 'step'; readonly id: FormatRuleId; readonly by: -1 | 1 }
  | { readonly kind: 'remove'; readonly id: FormatRuleId };

/** A section's checkbox: the collection leaves the rules of a scope out of its table, or takes them again. */
export interface OffChange {
  readonly kind: 'off';
  readonly scope: FormatScope;
  readonly leftOut: boolean;
}

/** A change made in the Formatting view: of a rule in its section, or of what the collection leaves out. */
export type RuleChange = ListChange | OffChange;

/** Why a field typed in **Color the cell of** is refused: one that starts with `$`. */
export function fieldProblem(field: string | undefined): string | undefined {
  return field?.trim().startsWith('$') === true ? text.formatting.fieldDollar : undefined;
}
