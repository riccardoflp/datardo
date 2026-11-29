/**
 * The list of colors that `connection.set-color`, `tree.set-database-color` and `tree.set-collection-color` ask
 * (`runner.ask`), and the dialog **Choose a color** that its **Custom color…** opens (`connection.custom-color`): the
 * eleven presets, **None**, for a collection what it follows, and **Custom color…**; then how the answer is read.
 */
import { colorOfText, type ConnectionColor } from '../../../shared/color';
import type { Json } from '../../../shared/engine-request';
import { jsonFields } from '../types';

/** The value of **Custom color…**. */
export const customValue = 'custom';

/** What the dialog **Choose a color** is opened with: the name on its line, and the color it starts on. */
export interface CustomColorStart {
  readonly name: string;
  readonly start: ConnectionColor;
}

/** Whether a question is the dialog **Choose a color**, which the window draws with its own dialog. */
export function isCustomColorQuestion(question: { readonly element?: string }): boolean {
  return question.element === 'connection.custom-color@dialog';
}

/** What the dialog **Choose a color** of a question is opened with; undefined for another question. */
export function customColorAboutOf(question: {
  readonly element?: string;
  readonly about?: Json;
}): CustomColorStart | undefined {
  if (!isCustomColorQuestion(question)) {
    return undefined;
  }
  const about = jsonFields(question.about);
  const name = about['name'];
  const start = colorOfText(about['start']);
  return typeof name === 'string' && start !== undefined ? { name, start } : undefined;
}
