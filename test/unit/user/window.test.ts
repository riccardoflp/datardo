/**
 * What the window adds to the cards of the user area: which commands Go to offers, the dialog of **New user** opened
 * again after the server refused the name, and the password the window keeps for that only.
 */
import { afterEach, describe, expect, it, vi } from 'vitest';
import { isOffered } from '../../../src/features/user/commands';
import { view as pageView } from '../../../src/features/user/show';
import type { Intent, IntentResult } from '../../../src/shared/bridge';
import type { ConnectionView } from '../../../src/shared/connection';
import { featureId, tabId } from '../../../src/shared/ids';
import type { AppState } from '../../../src/shared/state';
import { initialRunnerState, reduceRunner } from '../../../src/shared/state/runner';
import type { TabShows } from '../../../src/shared/state/tabs';
import {
  createAnswered,
  createUser,
  forgetPasswords,
  givenPassword,
  keepsPassword,
} from '../../../src/ui/pages/user/user-actions';
import { redisConnection, stateWith } from '../connection/context';
import { local, onShop, production } from './context';

const secret = 'Tr0ub4dor&3-not-logged';

/** The state with the connection current and, when `page` is given, a tab of that page active. */
function stateOn(connection: ConnectionView, page?: string): AppState {
  const state = stateWith([connection]);
  const shows: TabShows | undefined =
    page === undefined ? undefined : { kind: 'page', connection: connection.id, title: page, page };
  return {
    ...state,
    nav: { ...state.nav, current: connection.id },
    tabs:
      shows === undefined
        ? state.tabs
        : { ...state.tabs, tabs: [{ id: tabId('t1'), shows, lastActive: 1, loaded: true }], active: tabId('t1') },
  };
}

const onActions = ['user.change-password', 'user.grant-role', 'user.revoke-role', 'user.delete'];
const onRoles = ['user.edit-role', 'user.delete-role'];

describe('user.show', () => {
  it('is offered by Go to on a MongoDB connection, read-only or not, and not on Redis', () => {
    expect(isOffered(stateOn(local), 'user.show')).toBe(true);
    expect(isOffered(stateOn(production), 'user.show')).toBe(true);
    expect(isOffered(stateOn(redisConnection()), 'user.show')).toBe(false);
  });

  it('offers the commands on a user or a role while the page is the active tab, and none on a read-only connection', () => {
    for (const id of [...onActions, ...onRoles]) {
      expect(isOffered(stateOn(local, 'users'), id)).toBe(true);
      expect(isOffered(stateOn(local), id)).toBe(false);
      expect(isOffered(stateOn(local, 'server'), id)).toBe(false);
      expect(isOffered(stateOn(production, 'users'), id)).toBe(false);
    }
  });
});

describe('user.create', () => {
  afterEach(() => {
    forgetPasswords();
    vi.unstubAllGlobals();
  });

  it('is started from the page on the connection, the database in its arguments', () => {
    const shown = pageView({
      connection: local.id,
      readOnly: false,
      section: 'users',
      database: 'shop',
      filter: '',
      builtIn: false,
      users: { items: [], loading: false },
      roles: { items: [], loading: false },
    });
    const control = shown.users.create;
    if (control?.kind !== 'start') {
      throw new Error('Expected the button that creates a user');
    }
    expect(control.target).toEqual({ kind: 'connection', connection: local.id });
    expect(control.args).toMatchObject({ connection: local.id, database: 'shop' });
  });

  it('is offered by Go to on a connection that is not read-only', () => {
    expect(isOffered(stateOn(local), 'user.create')).toBe(true);
    expect(isOffered(stateOn(production), 'user.create')).toBe(false);
    expect(isOffered(stateOn(redisConnection()), 'user.create')).toBe(false);
  });

  it('keeps the password in the window only to open the dialog again, never sending it back through the start', async () => {
    const intents: Intent[] = [];
    const results: IntentResult[] = [{ kind: 'failed', message: 'User "app@shop" already exists' }, { kind: 'done' }];
    const start = vi.fn((intent: Intent): Promise<IntentResult> => {
      intents.push(intent);
      // The dialog opens with the password given back, and is answered.
      expect(givenPassword()).toBe(intents.length === 1 ? '' : secret);
      createAnswered({ name: 'app', database: 'shop', password: secret, roles: [], customData: '' });
      return Promise.resolve(results[intents.length - 1] ?? { kind: 'done' });
    });
    vi.stubGlobal('window', { datardo: { start } });
    await createUser({ kind: 'database', connection: local.id, database: 'shop' }, onShop({ database: 'shop' }));
    expect(intents).toHaveLength(2);
    expect(intents[1]?.args).toMatchObject({
      retry: { name: 'app', database: 'shop', roles: [], customData: '' },
      failure: 'User "app@shop" already exists',
    });
    expect(JSON.stringify(intents)).not.toContain(secret);
    expect(keepsPassword()).toBe(false);
  });

  it('leaves the password nowhere in the state once the notification of Copy password is closed (T21)', () => {
    // The notification of user.create, whose Copy password carries the password.
    const notification = {
      id: 'n1',
      level: 'success' as const,
      text: 'Created the user app@shop without roles.',
      actions: [
        {
          label: 'Copy password',
          feature: featureId('user.create'),
          target: { kind: 'database' as const, connection: local.id, database: 'shop' },
          args: { connection: local.id, database: 'shop', copyPassword: secret },
        },
      ],
      count: 1,
      time: 0,
    };
    const shown = reduceRunner(initialRunnerState, { slice: 'runner', type: 'notified', notification });
    expect(JSON.stringify(shown.notifications[0]?.actions)).toContain(secret);
    const closed = reduceRunner(shown, { slice: 'runner', type: 'notification-closed', id: 'n1' });
    expect(JSON.stringify(closed)).not.toContain(secret);
  });

  it('keeps nothing of a dialog it does not follow, nor of one closed', () => {
    createAnswered({ name: 'app', password: secret });
    expect(keepsPassword()).toBe(false);
    forgetPasswords();
    expect(givenPassword()).toBe('');
  });
});
