// Writes the JSON fixtures of the Rust user tests: node scripts/run-ts.mjs "$PWD" scripts/fixtures/user.ts core/features/tests/fixtures/user
// then: npx prettier --write core/features/tests/fixtures/user
/**
 * Writes the fixtures of the Rust port of the writes of `src/features/user`: what each feature returns (a question, a
 * read, a refusal or a plan) for the answers given so far, on `shop` of Local or of the read-only Production, as
 * TypeScript does it.
 */
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import * as create from '../../src/features/user/create';
import * as createRole from '../../src/features/user/create-role';
import * as deleteUser from '../../src/features/user/delete';
import * as deleteRole from '../../src/features/user/delete-role';
import * as editRole from '../../src/features/user/edit-role';
import * as grantRole from '../../src/features/user/grant-role';
import * as listRoles from '../../src/features/user/list-roles';
import * as revokeRole from '../../src/features/user/revoke-role';
import type { Json } from '../../src/shared/engine-request';
import type { Answers, Context, Outcome } from '../../src/shared/feature';
import { connectionId, featureId } from '../../src/shared/ids';
import { initialState } from '../../src/shared/state';

const out = process.argv[process.argv.length - 1] ?? '.';
mkdirSync(out, { recursive: true });

function connection(readOnly: boolean): Context['state']['connections']['saved'][number] {
  return {
    id: connectionId('c-local'),
    name: readOnly ? 'Production' : 'Local',
    engine: 'mongodb',
    hosts: 'db1:27017',
    readOnly,
    keepsUndo: true,
    address: 'mongodb://ada@db1:27017/app',
    secrets: {
      connectionString: true,
      password: true,
      secretOptions: [],
      keyPassword: false,
      sshPassword: false,
      passphrase: false,
    },
  };
}

function context(feature: string, readOnly: boolean): Context {
  const connections = { ...initialState.connections, loaded: true, keychain: true, saved: [connection(readOnly)] };
  return {
    feature: featureId(feature),
    now: Date.UTC(2026, 10, 18, 9),
    platform: 'windows',
    startedBy: 'user',
    target: { kind: 'database', connection: connectionId('c-local'), database: 'shop' },
    state: { ...initialState, connections },
  };
}

const plans: Record<string, (context: Context, answers: Answers) => Outcome> = {
  'user.create': create.plan,
  'user.create-role': createRole.plan,
  'user.delete': deleteUser.plan,
  'user.delete-role': deleteRole.plan,
  'user.edit-role': editRole.plan,
  'user.grant-role': grantRole.plan,
  'user.revoke-role': revokeRole.plan,
};

const reply = JSON.parse(
  readFileSync(join('test', 'fixtures', 'replies', 'mongodb-8.2-user-rolesInfo-shop.json'), 'utf8'),
) as unknown;
const shopRoles = listRoles.parse([reply], { connection: 'c-local', database: 'shop' }) as unknown as Json;
const signedInAsApp = { users: [{ user: 'app', db: 'shop' }], roles: [{ role: 'readWrite', db: 'shop' }] };
const notSignedIn = { users: [], roles: [] };
const onShop = (more: Record<string, Json> = {}): Record<string, Json> => ({
  connection: 'c-local',
  database: 'shop',
  ...more,
});
const secret = 'Tr0ub4dor&3-not-logged';

const cases: readonly { readonly feature: string; readonly readOnly?: boolean; readonly answers: Answers }[] = [
  { feature: 'user.create', answers: { args: onShop() } },
  { feature: 'user.create', answers: { args: { connection: 'c-local', database: null } } },
  {
    feature: 'user.create',
    answers: {
      args: onShop({
        retry: { name: 'app', database: 'crm', roles: [{ role: 'read', db: 'crm' }], customData: '{ a: 1 }' },
        failure: 'User "app@crm" already exists',
      }),
    },
  },
  {
    feature: 'user.create',
    answers: {
      args: onShop(),
      name: ' app ',
      database: '',
      password: secret,
      roles: 'readWrite@shop, clusterMonitor@admin',
      customData: '{ team: "billing", at: ObjectId() }',
    },
  },
  { feature: 'user.create', answers: { args: onShop(), name: 'app', password: secret, roles: [] } },
  { feature: 'user.create', answers: { args: onShop(), name: 'app', password: secret, customData: '{ team: ' } },
  { feature: 'user.create', answers: { args: onShop(), name: 'app', password: secret, customData: 'ISODate()' } },
  { feature: 'user.create', answers: { args: onShop({ copyPassword: secret }) } },
  { feature: 'user.create', readOnly: true, answers: { args: onShop() } },
  { feature: 'user.create-role', answers: { args: { connection: 'c-local', database: null } } },
  {
    feature: 'user.create-role',
    answers: {
      args: { connection: 'c-local', database: null },
      name: 'reader',
      database: ' ',
      privileges: '[{ resource: { db: "shop", collection: "" }, actions: ["find"] }]',
      inherits: [{ role: 'read', db: 'shop' }, { role: '' }],
    },
  },
  { feature: 'user.create-role', answers: { args: onShop(), name: 'reader', privileges: '{ a: 1 }' } },
  { feature: 'user.create-role', answers: { args: onShop(), name: 'reader', privileges: '[' } },
  { feature: 'user.create-role', readOnly: true, answers: { args: onShop() } },
  { feature: 'user.delete', answers: { args: onShop({ user: 'app' }) } },
  { feature: 'user.delete', answers: { args: onShop({ user: 'app' }), signedIn: signedInAsApp } },
  { feature: 'user.delete', answers: { args: onShop({ user: 'app' }), signedIn: { message: 'not authorized' } } },
  { feature: 'user.delete', readOnly: true, answers: { args: onShop({ user: 'app' }) } },
  { feature: 'user.delete-role', answers: { args: onShop({ role: 'reader' }) } },
  { feature: 'user.delete-role', answers: { args: onShop({ role: 'reader', builtIn: true }) } },
  { feature: 'user.delete-role', answers: { args: onShop({ role: 'enableSharding' }) } },
  { feature: 'user.edit-role', answers: { args: onShop({ role: 'reader' }) } },
  { feature: 'user.edit-role', answers: { args: onShop({ role: 'reader' }), roles: shopRoles } },
  {
    feature: 'user.edit-role',
    answers: { args: onShop({ role: 'reader' }), roles: shopRoles, privileges: '[]', inherits: 'read, dbAdmin@admin' },
  },
  { feature: 'user.edit-role', answers: { args: onShop({ role: 'nobody' }), roles: shopRoles } },
  { feature: 'user.edit-role', answers: { args: onShop({ role: 'reader' }), roles: shopRoles, privileges: '[' } },
  { feature: 'user.grant-role', answers: { args: onShop({ user: 'app', role: 'read', roleDatabase: 'reporting' }) } },
  { feature: 'user.grant-role', answers: { args: onShop({ user: 'app', role: 'clusterMonitor@admin' }) } },
  { feature: 'user.grant-role', answers: { args: onShop({ user: 'app', role: { role: 'read', db: '' } }) } },
  { feature: 'user.grant-role', answers: { args: onShop({ user: 'app', role: ' ' }) } },
  { feature: 'user.revoke-role', answers: { args: onShop({ user: 'app', role: 'read@reporting' }) } },
  {
    feature: 'user.revoke-role',
    answers: { args: onShop({ user: 'app', role: { role: 'read', db: 'shop' } }), signedIn: notSignedIn },
  },
  {
    feature: 'user.revoke-role',
    answers: { args: onShop({ user: 'app', role: 'readWrite' }), signedIn: signedInAsApp },
  },
  { feature: 'user.revoke-role', readOnly: true, answers: { args: onShop({ user: 'app', role: 'read' }) } },
];

writeFileSync(
  join(out, 'outcomes.json'),
  JSON.stringify(
    cases.map(({ feature, readOnly = false, answers }) => {
      const plan = plans[feature];
      if (plan === undefined) {
        throw new Error(`No plan for ${feature}`);
      }
      return { feature, readOnly, answers, outcome: plan(context(feature, readOnly), answers) };
    }),
  ),
);
