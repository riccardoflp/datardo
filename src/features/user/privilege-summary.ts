/**
 * Feature: user.privilege-summary
 *
 * The one line that says what a role grants: `shop.orders: find, insert · shop.*: find, insert, update, remove +3`.
 * Ported from Mongoster's `privilegeSummary`.
 */
import { type Role } from './types';

/** A privilege shows its first 4 actions in the summary, then `+N`. */
export const summaryActions = 4;

/** One privilege in the summary: `shop.*: find, insert, update, remove +3`. */
function privilegeText(resource: string, actions: readonly string[]): string {
  const shown = actions.slice(0, summaryActions).join(', ');
  const more = actions.length - summaryActions;
  return more > 0 ? `${resource}: ${shown} +${String(more)}` : `${resource}: ${shown}`;
}

/**
 * Feature: user.privilege-summary — what a role grants on one line, its privileges in the order the server reports
 * them; `(inherited only)` or `(none)` for a role with no privileges of its own.
 */
export function privilegeSummary(role: Pick<Role, 'privileges' | 'roles'>): string {
  if (role.privileges.length === 0) {
    return role.roles.length > 0 ? '(inherited only)' : '(none)';
  }
  return role.privileges.map((privilege) => privilegeText(privilege.resource, privilege.actions)).join(' · ');
}
