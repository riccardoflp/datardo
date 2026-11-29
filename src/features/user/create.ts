/**
 * Feature: user.create
 *
 * What the window keeps of creating a user from the dialog **New user**: the custom data typed, read as a document. The
 * core runs it (`core/features/src/user/create.rs`), sending the password and writing it everywhere with `***` (T21,
 * D41).
 */
import type { Json } from '../../shared/engine-request';
import { text } from './text';
import { isDocument, valueOfText } from './write/parsed';

/** The custom data typed: none when the field is empty, the document, or the message of `/custom-data`. */
export function customDataOf(typed: string, now: number): { readonly value?: Json } | { readonly problem: string } {
  if (typed.trim() === '') {
    return {};
  }
  const parsed = valueOfText(typed, now);
  if (!parsed.ok) {
    return { problem: text.create.customDataError(parsed.error.message) };
  }
  return isDocument(parsed.value) ? { value: parsed.value } : { problem: text.create.customDataNotObject };
}
