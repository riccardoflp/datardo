/**
 * The privileges of the dialog of a custom role, shared by `user.create-role` (**New role**) and `user.edit-role`
 * (**Edit reader@shop**): a list in mongosh syntax, read with `query.parse`; an empty field is no privileges.
 */
import type { Json } from '../../../shared/engine-request';
import { text } from '../text';
import { valueOfText } from './parsed';

/** The privileges typed, or why they cannot be sent: `/privileges` with the parser's error, or `/not-a-list`. */
export type TypedPrivileges =
  | { readonly kind: 'privileges'; readonly privileges: readonly Json[] }
  | { readonly kind: 'problem'; readonly reason: 'privileges' | 'not-a-list'; readonly message: string };

/** The privileges of the field: `[]` when it is empty. */
export function privilegesOf(typed: string, now: number): TypedPrivileges {
  if (typed.trim() === '') {
    return { kind: 'privileges', privileges: [] };
  }
  const parsed = valueOfText(typed, now);
  if (!parsed.ok) {
    return { kind: 'problem', reason: 'privileges', message: text.createRole.privilegesError(parsed.error.message) };
  }
  return Array.isArray(parsed.value)
    ? { kind: 'privileges', privileges: parsed.value as readonly Json[] }
    : { kind: 'problem', reason: 'not-a-list', message: text.createRole.notAList };
}
