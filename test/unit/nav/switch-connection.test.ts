import { describe, expect, it } from 'vitest';
import { switcherGroups, switcherView } from '../../../src/features/nav/switch-connection';
import { cacheLocal, connection, input, local, production, staging } from './inputs';

const connections = [local, staging, production, cacheLocal];

describe('nav.switch-connection', () => {
  it('lists Local and Staging under no heading, then the heading Live with Production', () => {
    const groups = switcherGroups([local, staging, production], undefined, '');
    expect(groups.map((group) => [group.folder, group.rows.map((row) => row.connection.name)])).toEqual([
      [undefined, ['Local', 'Staging']],
      ['Live', ['Production']],
    ]);
  });

  it('shows a dot that turns for a connection that is reconnecting', () => {
    const reconnecting = connection('r', 'R', 'mongodb', { status: { kind: 'reconnecting', reason: 'lost' } });
    expect(switcherGroups([reconnecting], undefined, '')[0]?.rows[0]?.dot).toBe('turning-warning');
  });

  it('filters by name, folder or engine, whatever the case', () => {
    const names = (filter: string): string[] =>
      switcherGroups(connections, undefined, filter).flatMap((group) => group.rows.map((row) => row.connection.name));
    expect(names('red')).toEqual(['Cache local']);
    expect(names('live')).toEqual(['Production']);
    expect(switcherView(input({ connections }), 'zz').empty).toBe('No connection matches "zz".');
  });

  it('with no saved connection reads No connections yet., above Add connection', () => {
    expect(switcherView(input(), '')).toMatchObject({
      empty: 'No connections yet.',
      add: { label: 'Add connection', element: 'connection.add@connection-switcher' },
    });
  });
});
