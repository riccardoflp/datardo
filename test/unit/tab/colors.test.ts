import { describe, expect, it } from 'vitest';
import { tabColor, type GroupConnection } from '../../../src/features/tab/groups';
import type { TabShows } from '../../../src/shared/state/tabs';
import { saved } from './harness';

const local = saved('local', 'Local', 'mongodb', {
  color: 'red',
  databaseColors: { shop: 'teal' },
  collectionColors: { 'shop.orders': 'none' },
});

function page(page: string, database?: string, of?: readonly string[], title = page): TabShows {
  return {
    kind: 'page',
    connection: local.id,
    page,
    title,
    ...(database === undefined ? {} : { database }),
    ...(of === undefined ? {} : { of }),
  };
}

describe('tab.groups', () => {
  it('colors the pages of one collection, of a bucket, of a database, and none of the whole connection', () => {
    const connection: GroupConnection = {
      id: local.id,
      name: 'Local',
      state: 'connected',
      color: 'red',
      databaseColors: { shop: 'teal' },
      collectionColors: { 'shop.orders': '#1e90ff', 'media.fs.files': 'pink' },
    };
    const examples: readonly (readonly [TabShows, string | undefined])[] = [
      [page('watch', 'shop', ['orders']), '#1e90ff'],
      [page('watch', 'shop'), 'teal'],
      [page('watch'), undefined],
      [page('advisor', 'shop', ['users']), 'teal'],
      [page('history', 'shop', ['orders', '{"$oid":"65f1"}']), '#1e90ff'],
      [page('gridfs', 'media', ['fs']), 'pink'],
      [page('compare', 'shop', ['shop.orders']), '#1e90ff'],
      [page('structure', 'shop'), 'teal'],
      [page('overview'), undefined],
      [page('search'), undefined],
      [{ kind: 'playground', connection: local.id, title: 'Playground 1' }, undefined],
    ];
    for (const [shows, color] of examples) {
      expect(tabColor(shows, connection), JSON.stringify(shows)).toBe(color);
    }
  });
});
