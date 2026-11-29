import { describe, expect, it } from 'vitest';
import { disabledReason, otherConnections } from '../../../src/features/nav/open-on-another-connection';
import { view as scopeBar } from '../../../src/features/nav/scope-bar';
import type { ActiveTab } from '../../../src/features/nav/types';
import { cacheLocal, connection, input, local, ordersTab, production, staging } from './inputs';

const cacheStaging = connection('cache-staging', 'Cache staging', 'redis');
const keysTab: ActiveTab = { kind: 'keys', connection: cacheLocal.id, database: 3, separator: ':' };
const all = [local, staging, production, cacheLocal, cacheStaging];

describe('nav.open-on-another-connection', () => {
  it('offers the others of the same engine and never the tab’s own', () => {
    expect(otherConnections(input({ connections: all, activeTab: ordersTab })).map((each) => each.name)).toEqual([
      'Staging',
      'Production',
    ]);
    expect(otherConnections(input({ connections: all, activeTab: keysTab })).map((each) => each.name)).toEqual([
      'Cache staging',
    ]);
  });

  it('with Local the only MongoDB connection, is disabled and says why', () => {
    const nav = input({ connections: [local, cacheLocal], activeTab: ordersTab });
    expect(disabledReason(nav)).toBe('No other MongoDB connection.');
    expect(scopeBar(nav).openOnAnother).toMatchObject({ disabled: true, tooltip: 'No other MongoDB connection.' });
  });

  it('is not shown on Home', () => {
    expect(scopeBar(input({ connections: all })).openOnAnother).toBeUndefined();
  });
});
