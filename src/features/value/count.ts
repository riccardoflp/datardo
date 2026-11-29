/**
 * Feature: value.count — the texts of the size of a value in its own unit (bytes, fields, elements, members, entries),
 * for the key's lines and the notes of the pages. The core reads the count (`core/features/src/value/count.rs`).
 */
import { counted, itemWords, readText } from './text';
import { type ValueType } from './types';

/** What a count gives. */
export interface ValueCount {
  readonly count: number;
}

/** The count as the key's lines show it: **1,204 bytes**, **2 fields**, **1 element**, **1,000 entries**. */
export function countText(type: ValueType, count: number): string {
  const [one, many] = itemWords[type];
  return counted(count, one, many);
}

/** The note of a table with a filter: *38 fields found of 1,204*, *1 field found of 12*. */
export function foundText(type: ValueType, found: number, total: number): string {
  return readText.found(countText(type, found), countText(type, total).replace(/ \S+$/u, ''));
}

/** The note of the compact form: *First 20 of 1,204 fields.* */
export function firstItemsText(type: ValueType, shownCount: number, total: number): string {
  return readText.firstItems(shownCount, countText(type, total));
}
