/**
 * Feature: user.list-roles
 *
 * What the core gives for the roles of one database or of all of them (`core/features/src/user/list_roles.rs`): with
 * **All databases**, first the databases that have custom roles, then the roles, custom roles first, then by database
 * and by name.
 */
import { type Role } from './types';

/** What a round of the read answers: the databases that have custom roles, or the roles. */
export type RolesRead =
  | { readonly kind: 'custom-role-databases'; readonly databases: readonly string[] }
  | { readonly kind: 'roles'; readonly roles: readonly Role[] };
