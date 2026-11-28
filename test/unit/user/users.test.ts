import { describe, expect, it } from 'vitest';
import * as create from '../../../src/features/user/create';
import type { Answers, Outcome, Plan } from '../../../src/shared/feature';
import {
  contextOn,
  local,
  planOf,
  production,
  questionOf,
  refusalOf,
  sentCommand,
  started,
  stepTexts,
} from './context';

const secret = 'Tr0ub4dor&3-not-logged';

/** Everything of a plan a person or the Log can read: its title, its steps' texts, its danger and its notifications. */
function readable(plan: Plan): string {
  const notes = plan.after.flatMap((after) => (after.kind === 'notify' ? [after.text, after.details ?? ''] : []));
  return JSON.stringify([plan.title, stepTexts(plan), plan.danger, plan.undo, notes]);
}

function createWith(answers: Answers, database = 'shop'): Outcome {
  return create.plan(contextOn('user.create'), started({ connection: local.id, database }, answers));
}

describe('user.create', () => {
  it('starts with shop and readWrite in shop, or with admin and no role for All databases', () => {
    const shop = questionOf(createWith({}));
    expect(shop.fields.find((field) => field.key === 'database')).toMatchObject({ default: 'shop' });
    expect(shop.fields.find((field) => field.key === 'roles')).toMatchObject({ default: 'readWrite@shop' });
    const all = questionOf(create.plan(contextOn('user.create'), started({ connection: local.id, database: null })));
    expect(all.fields.find((field) => field.key === 'database')).toMatchObject({ default: 'admin' });
    expect(all.fields.find((field) => field.key === 'roles')).toMatchObject({ default: '' });
    expect(all.fields.find((field) => field.key === 'password')).toMatchObject({ secret: true });
  });

  it('sends createUser to shop with the roles and the password as typed, and writes it *** in the Log', () => {
    const roles = [
      { role: 'readWrite', db: 'shop' },
      { role: 'clusterMonitor', db: 'admin' },
    ];
    const plan = planOf(createWith({ name: 'app', database: 'shop', password: secret, roles, customData: '' }));
    expect(sentCommand(plan)).toEqual({
      database: 'shop',
      command: { createUser: 'app', pwd: secret, roles: ['readWrite', { role: 'clusterMonitor', db: 'admin' }] },
    });
    expect(stepTexts(plan).map((line) => `[user.create] ${line}`)).toEqual([
      '[user.create] db.getSiblingDB("shop").runCommand({ createUser: "app", pwd: "***", roles: ["readWrite", { role: "clusterMonitor", db: "admin" }] })',
    ]);
    expect(readable(plan)).not.toContain(secret);
  });

  it('reads the roles written whole as the dialog starts them', () => {
    const plan = planOf(createWith({ name: 'app', password: secret, roles: 'readWrite@shop, clusterMonitor@admin' }));
    expect(sentCommand(plan).command).toMatchObject({ roles: ['readWrite', { role: 'clusterMonitor', db: 'admin' }] });
  });

  it('sends customData only when some is typed, and refuses custom data that is not an object', () => {
    const without = planOf(createWith({ name: 'app', password: secret, roles: [], customData: '' }));
    expect(sentCommand(without).command).not.toHaveProperty('customData');
    const billing = planOf(createWith({ name: 'app', password: secret, customData: '{ team: "billing" }' }));
    expect(sentCommand(billing).command).toMatchObject({ customData: { team: 'billing' } });
    expect(refusalOf(createWith({ name: 'app', password: secret, customData: '[1, 2]' }))).toEqual({
      code: 'user.create/custom-data',
      message: 'Custom data must be an object',
    });
    expect(refusalOf(createWith({ name: 'app', password: secret, customData: '{ team: ' })).message).toMatch(
      /^Custom data: /,
    );
  });

  it('refuses a name of spaces only, and sends the name without the spaces around it', () => {
    expect(refusalOf(createWith({ name: '   ', password: secret }))).toEqual({
      code: 'user.create/no-name',
      message: 'Enter the name of the user.',
    });
    expect(sentCommand(planOf(createWith({ name: '  app ', password: secret }))).command).toMatchObject({
      createUser: 'app',
    });
  });

  it('refuses an empty password', () => {
    expect(refusalOf(createWith({ name: 'app', password: '' }))).toEqual({
      code: 'user.create/no-password',
      message: 'Enter a password, or generate one.',
    });
  });

  it('says a user was created without roles, and Copy password copies it and sends nothing', () => {
    const plan = planOf(createWith({ name: 'app', password: secret, roles: [] }));
    const [notify] = plan.after;
    expect(notify).toMatchObject({
      kind: 'notify',
      level: 'success',
      text: 'Created the user app@shop without roles.',
    });
    const action = notify?.kind === 'notify' ? notify.actions?.[0] : undefined;
    expect(action).toMatchObject({ label: 'Copy password', feature: 'user.create' });
    const copy = planOf(create.plan(contextOn('user.create'), { args: action?.args ?? null }));
    expect(copy.steps).toEqual([]);
    expect(copy.after).toEqual([{ kind: 'copy', text: secret }]);
    expect(plan.after).toContainEqual({ kind: 'refresh', connection: local.id });
    expect(plan.publishes).toBe(false);
    expect(plan.undo).toHaveProperty('cannot');
  });

  it('is refused on a read-only connection before anything is asked', () => {
    const outcome = create.plan(
      contextOn('user.create', production),
      started({ connection: production.id, database: 'shop' }),
    );
    expect(refusalOf(outcome).code).toBe('user.create/read-only');
  });
});
