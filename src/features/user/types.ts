/**
 * What the cards of the user area share in the window: a user and a role as the reads return them, the user the
 * connection is signed in as, and the controls of the page and the inspector. Values cross as canonical Extended JSON
 * (R5.5).
 */
import type { Json } from '../../shared/engine-request';
import { type ConnectionId } from '../../shared/ids';
import { type Target } from '../../shared/target';

/** A JSON object, as a reader of arguments and replies sees it. */
export type JsonRecord = Readonly<Record<string, Json>>;

/** Whether a value is a JSON object (not an array, not null). */
export function isRecord(value: unknown): value is JsonRecord {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

/** One role, by its name and the database where it is defined: `read@reporting`. */
export interface RoleRef {
  readonly role: string;
  readonly db: string;
}

/** A user by its name and its database: `app@shop`. */
export interface UserRef {
  readonly user: string;
  readonly db: string;
}

/** What a role allows on one resource: the text of the resource (`shop.*`), its actions, and the resource as sent. */
export interface Privilege {
  readonly resource: string;
  readonly actions: readonly string[];
  /** The privilege as the server reported it, `{ resource, actions }`, to be sent back the same. */
  readonly document: Json;
}

/** A server user, as `user.list` returns it. */
export interface User extends UserRef {
  readonly roles: readonly RoleRef[];
  readonly mechanisms: readonly string[];
  /** Its custom data, when it has some, as canonical Extended JSON. */
  readonly customData?: Json;
  /** The whole document the server returned, as canonical Extended JSON. */
  readonly document: JsonRecord;
}

/** A role, built-in or custom, as `user.list-roles` returns it. */
export interface Role extends RoleRef {
  readonly isBuiltin: boolean;
  /** Its own privileges, without those it inherits. */
  readonly privileges: readonly Privilege[];
  /** The roles it inherits directly. */
  readonly roles: readonly RoleRef[];
  readonly document: JsonRecord;
}

/** Who the connection is signed in as, as `user.signed-in` returns it; both empty when it did not sign in. */
export interface SignedInUser {
  readonly users: readonly UserRef[];
  readonly roles: readonly RoleRef[];
}

/** `role@database`, the whole name of a role (`user.role-reference`, rule 1). */
export function roleKey(role: RoleRef): string {
  return `${role.role}@${role.db}`;
}

/** `name@database`, the whole name of a user. */
export function userKey(user: UserRef): string {
  return `${user.user}@${user.db}`;
}

/** Whether two references name the same role. */
export function isSameRole(first: RoleRef, second: RoleRef): boolean {
  return first.role === second.role && first.db === second.db;
}

/** Whether the connection is signed in as the user; "no" when it is not known (`user.signed-in`). */
export function isSignedInAs(signedIn: SignedInUser | undefined, user: UserRef): boolean {
  return signedIn?.users.some((each) => each.user === user.user && each.db === user.db) ?? false;
}

/** A role of arguments or answers: `{ role, db }`, `"read"` in `database`, or `read@reporting`. */
export function roleOf(value: unknown, database: string): RoleRef | undefined {
  if (typeof value === 'string') {
    const text = value.trim();
    const at = text.lastIndexOf('@');
    if (text === '') {
      return undefined;
    }
    return at > 0
      ? { role: text.slice(0, at).trim(), db: text.slice(at + 1).trim() || database }
      : { role: text, db: database };
  }
  if (!isRecord(value)) {
    return undefined;
  }
  const role = typeof value['role'] === 'string' ? value['role'].trim() : '';
  const db = typeof value['db'] === 'string' && value['db'].trim() !== '' ? value['db'].trim() : database;
  return role === '' ? undefined : { role, db };
}

/**
 * The rows of roles of a dialog (`user.create`'s **Roles**, `user.create-role`'s **Inherits**): an array of `{ role,
 * db }` from the rows, or a text of roles written whole and separated by commas (`readWrite@shop, clusterMonitor@admin`,
 * a bare name being in `database`). Rows with no role are left out.
 */
export function rolesOf(value: unknown, database: string): readonly RoleRef[] {
  const items: readonly unknown[] = Array.isArray(value)
    ? (value as readonly unknown[])
    : typeof value === 'string'
      ? value.split(',')
      : [];
  return items.flatMap((item) => {
    const role = roleOf(item, database);
    return role === undefined ? [] : [role];
  });
}

/** A control of the page or the inspector: a feature it starts, or a text it copies. */
export type UserControl =
  | {
      readonly kind: 'start';
      readonly label: string;
      readonly tooltip?: string;
      /** The control's identifier, written whole, as `data-feature` carries it. */
      readonly element: string;
      readonly feature: string;
      readonly target: Target;
      readonly args: Json;
    }
  | { readonly kind: 'copy'; readonly label: string; readonly text: string };

/** What the controls of a user or a role start with: its connection, its database and its name. */
export interface Started {
  readonly connection: ConnectionId;
  readonly database: string;
}

/**
 * A control that starts a feature on the database of a user or a role, named in its arguments. Its target is the
 * connection, so that the Log names the database of each step whole: `db.getSiblingDB("shop")`.
 */
export function startControl(
  label: string,
  ids: { readonly element: string; readonly feature: string; readonly tooltip?: string },
  on: Started,
  args: Readonly<Record<string, Json>>,
): UserControl {
  return {
    kind: 'start',
    label,
    ...(ids.tooltip === undefined ? {} : { tooltip: ids.tooltip }),
    element: ids.element,
    feature: ids.feature,
    target: { kind: 'connection', connection: on.connection },
    args: { connection: on.connection, database: on.database, ...args },
  };
}
