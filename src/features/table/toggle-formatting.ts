/**
 * Feature: table.toggle-formatting
 *
 * Shows every table without its colors, and back, without changing a rule. The choice is for every tab and is
 * remembered across starts, in `formatting.json`.
 */
import { text } from './text';

/** The title of the command and of the button now: **Hide formatting** while it is shown, **Show formatting** else. */
export function toggleTitle(hidden: boolean): string {
  return hidden ? text.formatting.show : text.formatting.hide;
}
