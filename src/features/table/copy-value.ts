/**
 * Feature: table.copy-value
 *
 * Copies the value of the selected cell in mongosh syntax: on one line, with its type, whole, never in the short form
 * of the cell. It writes nothing.
 */
import type { Json } from '../../shared/engine-request';
import { formattedValue } from '../query/format';

/** The text **Copy value** copies: the value as `query.format` writes it, `NumberLong(1204)`, `Double(5)`, `["a", "b"]`. */
export function copiedValue(value: Json): string {
  return formattedValue(value);
}
