/**
 * Go to of `manage.rename-database`: the command is listed, and offered on a connection that is not read-only, also
 * with no tab of a database open, where the core asks for the database first.
 */
import { describe, expect, it } from 'vitest';
import { commands, isOffered } from '../../../src/features/manage/commands';
import { mongoConnection, stateOf } from '../tree/context';

describe('manage.rename-database', () => {
  it('Go to lists Rename database… after Rename collection…, offered with no tab open but not on a read-only connection', () => {
    const ids: readonly string[] = commands.map((each) => each.id);
    expect(ids.indexOf('manage.rename-database')).toBe(ids.indexOf('manage.rename-collection') + 1);
    expect(commands.find((each) => each.id === 'manage.rename-database')?.title).toBe('Rename database…');
    expect(isOffered(stateOf(), 'manage.rename-database')).toBe(true);
    const readOnly = mongoConnection({ readOnly: true });
    expect(isOffered(stateOf({ connections: [readOnly] }), 'manage.rename-database')).toBe(false);
  });
});
