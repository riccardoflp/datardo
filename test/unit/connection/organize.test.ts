import { describe, expect, it } from 'vitest';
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
});
