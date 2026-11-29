/**
 * What the window of the user area decides about the page's reads: which reads each reason starts, the second round of
 * the roles of **All databases**, and what the page says of the signed-in user. The core runs the reads themselves.
 */
import { describe, expect, it } from 'vitest';
import { pageReads, secondRolesRead } from '../../../src/features/user/page/reads';
import { signedInText } from '../../../src/features/user/signed-in';
import { local } from './context';

describe('user.list-roles', () => {
  const input = { connection: local.id, builtIn: true, known: ['shop', 'crm', 'reporting'] };

  it('reads the roles of admin and the databases with custom roles once the first round has named them', () => {
    const second = secondRolesRead(input, { kind: 'custom-role-databases', databases: ['admin', 'crm', 'shop'] });
    expect(second).toEqual({
      key: 'roles',
      read: 'user.list-roles',
      args: {
        connection: local.id,
        database: null,
        builtIn: true,
        known: ['shop', 'crm', 'reporting'],
        customRoleDatabases: ['admin', 'crm', 'shop'],
      },
    });
  });

  it('reads the roles of every database the page lists when admin.system.roles cannot be read', () => {
    expect(secondRolesRead(input, null)?.args).toMatchObject({ customRoleDatabases: null });
    expect(secondRolesRead(input, { kind: 'roles', roles: [] })).toBeUndefined();
  });
});

describe('user.signed-in', () => {
  it('says app@admin and readWrite@shop', () => {
    const signedIn = { users: [{ user: 'app', db: 'admin' }], roles: [{ role: 'readWrite', db: 'shop' }] };
    expect(signedInText({ kind: 'read', signedIn })).toBe('Connected as app@admin · roles readWrite@shop');
  });

  it('says what no user without credentials means', () => {
    expect(signedInText({ kind: 'read', signedIn: { users: [], roles: [] } })).toBe(
      'Connected without signing in: access control may be disabled on this server, so users and roles take effect only once it is enabled.',
    );
  });

  it('says the user is unknown when the command fails, and the lists are read all the same', () => {
    expect(signedInText({ kind: 'failed', message: 'not authorized' })).toBe('Signed-in user unknown: not authorized');
    const reads = pageReads('opened', { connection: local.id, database: 'shop', builtIn: false, known: [] });
    expect(reads.map((each) => each.key)).toEqual(['databases', 'users', 'roles', 'signed-in']);
  });
});
