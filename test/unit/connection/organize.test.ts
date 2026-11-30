import { describe, expect, it } from 'vitest';
import { connectionId } from '../../../src/shared/ids';
import { view as folderMenu } from '../../../src/features/connection/folder-menu';

describe('connection.folder-menu', () => {
  it('offers its entries, each starting its feature with the folder', () => {
    const menu = folderMenu({ folder: 'Work', place: 'home' });
    expect(menu.element).toBe('connection.folder-menu@home');
    expect(menu.entries.map((each) => (each.kind === 'item' ? each.feature : '—'))).toEqual([
      'connection.add',
      '—',
      'connection.rename-folder',
      'connection.remove-folder',
      '—',
      'connection.import',
      'connection.export',
    ]);
  });

  it('gives each entry the element of its place', () => {
    const menu = folderMenu({ folder: 'Work', place: 'connection-switcher' });
    expect(menu.entries.flatMap((each) => (each.kind === 'item' ? [each.element] : []))).toEqual([
      'connection.add@connection-switcher',
      'connection.rename-folder@connection-switcher',
      'connection.remove-folder@connection-switcher',
      'connection.import@connection-switcher',
      'connection.export@connection-switcher',
    ]);
  });

  it('starts with Paste while a connection is on the clipboard, and with Add connection otherwise', () => {
    const copied = folderMenu({
      folder: 'Live',
      place: 'home',
      clipboard: { connection: connectionId('c-prod'), cut: false },
    });
    expect(copied.entries.slice(0, 3)).toEqual([
      { kind: 'item', label: 'Paste', feature: 'connection.paste', element: 'connection.paste@home' },
      { kind: 'separator' },
      { kind: 'item', label: 'Add connection', feature: 'connection.add', element: 'connection.add@home' },
    ]);
    expect(folderMenu({ folder: 'Live', place: 'home' }).entries[0]).toMatchObject({ label: 'Add connection' });
  });
});
