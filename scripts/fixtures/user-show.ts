// Writes the JSON fixture of the Rust test of user.show: node scripts/run-ts.mjs "$PWD" scripts/fixtures/user-show.ts core/features/tests/fixtures/user
// then: npx prettier --write core/features/tests/fixtures/user/show.json
/**
 * What the Users and roles page shows, and what `user.show` plans, as the TypeScript gives them, so that
 * `core/features/src/user/show.rs` gives the same JSON (`show.json`).
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import * as show from '../../src/features/user/show';
import type { Role, RoleRef, User } from '../../src/features/user/types';
import { contextOn, local } from '../../test/unit/user/context';

const folder = process.argv[process.argv.length - 1] ?? '.';

function user(name: string, db: string, roles: readonly RoleRef[] = []): User {
  return { user: name, db, roles, mechanisms: ['SCRAM-SHA-256'], document: { user: name, db } };
}

function role(name: string, db: string, more: Partial<Role> = {}): Role {
  return { role: name, db, isBuiltin: false, privileges: [], roles: [], document: { role: name, db }, ...more };
}

const app = user('app', 'shop', [
  { role: 'readWrite', db: 'shop' },
  { role: 'read', db: 'reporting' },
]);

const out = {
  view: show.view({
    connection: local.id,
    readOnly: false,
    section: 'users',
    database: 'shop',
    filter: '',
    builtIn: false,
    listed: ['shop', 'crm'],
    users: { items: [app, user('bob', 'crm')], loading: false },
    roles: {
      items: [
        role('reader', 'shop', {
          privileges: [{ resource: 'shop.orders', actions: ['find', 'insert'], document: null }],
          roles: [{ role: 'read', db: 'shop' }],
        }),
        role('read', 'shop', { isBuiltin: true }),
      ],
      loading: false,
    },
    signedIn: { kind: 'failed', message: 'denied' },
  }),
  plan: show.plan(contextOn('user.show'), { args: { connection: local.id, database: 'shop' } }),
};

mkdirSync(folder, { recursive: true });
writeFileSync(join(folder, 'show.json'), `${JSON.stringify(out, null, 1)}\n`, 'utf8');
