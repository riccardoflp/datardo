/**
 * What the cards of the connection area share: where the connections are in the app's state, the form as the window
 * sends it, what is known of the files the form names, and the connection a feature was started on.
 */
import type { Json } from '../../shared/engine-request';

/** What is known of the files the form names: those that do not exist. A file not listed is taken as there. */
export interface FileFacts {
  readonly missing: readonly string[];
}

/** No file known to be missing: what a pure plan knows before the core looks. */
export const noFileMissing: FileFacts = { missing: [] };

/** The fields of a JSON object; empty for any other value. */
export function jsonFields(value: Json | undefined): Readonly<Record<string, Json>> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
    ? (value as Readonly<Record<string, Json>>)
    : {};
}
