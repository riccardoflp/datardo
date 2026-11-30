import { describe, expect, it } from 'vitest';
import { view, type MenuEntry } from '../../../src/features/connection/menu';
import type { ConnectionStateName } from '../../../src/shared/connection';
import { mongoConnection, redisConnection, stateWith } from './context';

function labels(entries: readonly MenuEntry[]): readonly string[] {
  return entries.map((entry) => (entry.kind === 'item' ? entry.label : '—'));
}

const local = mongoConnection();

function menuIn(state: ConnectionStateName, readOnly = false) {
  const connection = { ...local, readOnly };
  return view({
    connections: stateWith([connection], { [local.id]: state }).connections,
    connection,
    place: 'connection-island',
  });
}

describe('connection.menu', () => {
  it('offers Connect on a connection not connected, then the other groups', () => {
    expect(labels(menuIn('not-connected').entries)).toEqual([
      'Connect',
      'Open overview',
      '—',
      'Cut',
      'Copy',
      '—',
      'Edit connection…',
      'Duplicate',
      'Copy connection string',
      '—',
      'Move to folder…',
      'Set color…',
      'Exclude from searches',
      'Make read-only',
      'Stop keeping undo history',
      'Link a Redis connection…',
      '—',
      'Back up…',
      'Restore from backup…',
      'Schedule…',
      '—',
      'Remove connection',
    ]);
  });

  it('offers Back up and Restore from backup on a MongoDB connection, Back up only on a read-only one', () => {
    expect(labels(menuIn('connected', true).entries)).toContain('Back up…');
    expect(labels(menuIn('connected', true).entries)).not.toContain('Restore from backup…');
    const island = menuIn('connected').entries.filter(
      (entry) => entry.kind === 'item' && entry.feature.startsWith('backup.'),
    );
    expect(island.map((entry) => entry.kind === 'item' && entry.element)).toEqual([
      'backup.create@connection-island',
      'backup.restore@connection-island',
    ]);
  });

  it('offers Disconnect on a connected connection, and Reconnect on a lost one', () => {
    expect(labels(menuIn('connected').entries).slice(0, 2)).toEqual(['Disconnect', 'Open overview']);
    expect(labels(menuIn('reconnecting').entries).slice(0, 3)).toEqual(['Disconnect', 'Reconnect', 'Open overview']);
    expect(labels(menuIn('failed').entries).slice(0, 3)).toEqual(['Connect', 'Reconnect', 'Open overview']);
  });

  it('offers Allow changes on a read-only connection', () => {
    expect(labels(menuIn('not-connected', true).entries)).toContain('Allow changes');
    expect(labels(menuIn('not-connected', true).entries)).not.toContain('Make read-only');
  });

  it('gives each entry the element of its place', () => {
    const menu = view({
      connections: stateWith([local]).connections,
      connection: local,
      place: 'connection-switcher',
    });
    expect(menu.element).toBe('connection.menu@connection-switcher');
    expect(menu.label).toBe('Menu of Local');
    expect(menu.entries[0]).toEqual({
      kind: 'item',
      label: 'Connect',
      feature: 'connection.connect',
      element: 'connection.connect@connection-switcher',
    });
  });

  it('shows Exclude from searches after Set color… on MongoDB and Redis, and Include in searches once excluded, read-only too', () => {
    const cache = redisConnection();
    for (const connection of [local, cache]) {
      const entries = labels(
        view({ connections: stateWith([connection]).connections, connection, place: 'home' }).entries,
      );
      expect(entries[entries.indexOf('Set color…') + 1]).toBe('Exclude from searches');
    }
    const excluded = { ...local, excluded: true as const, readOnly: true };
    const menu = view({
      connections: stateWith([excluded]).connections,
      connection: excluded,
      place: 'connection-switcher',
    });
    const entries = labels(menu.entries);
    expect(entries[entries.indexOf('Set color…') + 1]).toBe('Include in searches');
    expect(entries).not.toContain('Exclude from searches');
    expect(menu.entries.find((entry) => entry.kind === 'item' && entry.label === 'Include in searches')).toEqual({
      kind: 'item',
      label: 'Include in searches',
      feature: 'tree.exclude-from-searches',
      element: 'tree.exclude-from-searches@connection-switcher',
      args: { connection: local.id, action: 'include', scope: 'connection' },
    });
  });

  it('every connection, read-only ones included, shows Cut and Copy after Open overview, and Paste only with a connection copied', () => {
    for (const readOnly of [false, true]) {
      expect(labels(menuIn('not-connected', readOnly).entries).slice(2, 6)).toEqual(['—', 'Cut', 'Copy', '—']);
    }
    const connection = { ...local };
    const connections = stateWith([connection], { [local.id]: 'not-connected' }).connections;
    for (const place of ['home', 'connection-switcher', 'connection-island'] as const) {
      const copied = view({ connections, connection, place, clipboard: { connection: local.id, cut: false } });
      expect(labels(copied.entries).slice(2, 7)).toEqual(['—', 'Cut', 'Copy', 'Paste', '—']);
      const paste = copied.entries.find((entry) => entry.kind === 'item' && entry.label === 'Paste');
      expect(paste).toMatchObject({ feature: 'connection.paste', element: `connection.paste@${place}` });
    }
  });
});
