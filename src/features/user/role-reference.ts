/**
 * Feature: user.role-reference
 *
 * One role in the forms the window needs, the label of a table (`read@reporting`, or `readWrite` beside a user of its
 * database) and the whole name, and the names a field for a role suggests. Ported from Mongoster's `refText`,
 * `roleLabel`, `roleKey` and `ADMIN_ONLY`.
 */
import { roleKey, type Role, type RoleRef } from './types';

/** The built-in roles a field for a role suggests, in this order (rule 4). */
export const builtInRoleNames = [
  'read',
  'readWrite',
  'dbAdmin',
  'dbOwner',
  'userAdmin',
  'clusterAdmin',
  'clusterManager',
  'clusterMonitor',
  'hostManager',
  'backup',
  'restore',
  'readAnyDatabase',
  'readWriteAnyDatabase',
  'userAdminAnyDatabase',
  'dbAdminAnyDatabase',
  'enableSharding',
  'root',
] as const;

/** The built-in roles that exist in every database; the others exist only in `admin` (rule 5). */
const inEveryDatabase: ReadonlySet<string> = new Set(['read', 'readWrite', 'dbAdmin', 'dbOwner', 'userAdmin']);

/** Feature: user.role-reference — the whole name of a role: `read@reporting` (rule 1). */
export function roleName(role: RoleRef): string {
  return roleKey(role);
}

/**
 * Feature: user.role-reference — the label of a role beside a user or a role of `database`: the role alone when it is
 * of that database, the whole name otherwise (rule 2).
 */
export function roleLabel(role: RoleRef, database: string): string {
  return role.db === database ? role.role : roleName(role);
}

/**
 * Feature: user.role-reference — the names suggested: the built-in roles in their order, then the custom roles read,
 * each name once (rule 4).
 */
export function suggestedRoles(customRoles: readonly Pick<Role, 'role' | 'isBuiltin'>[]): readonly string[] {
  const custom = customRoles.filter((role) => !role.isBuiltin).map((role) => role.role);
  return [...new Set<string>([...builtInRoleNames, ...custom])];
}

/** Feature: user.role-reference — whether a built-in role exists only in `admin`, which its field then chooses (rule 5). */
export function existsOnlyInAdmin(name: string): boolean {
  const trimmed = name.trim();
  return (builtInRoleNames as readonly string[]).includes(trimmed) && !inEveryDatabase.has(trimmed);
}

/** The database beside a field for a role once its name is typed: `admin` for a role that exists only there. */
export function databaseForRole(name: string, database: string): string {
  return existsOnlyInAdmin(name) ? 'admin' : database;
}
