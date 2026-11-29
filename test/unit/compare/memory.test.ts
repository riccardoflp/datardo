import { describe, expect, it } from 'vitest';
import { choicesOf, keptOf, leftOfShows } from '../../../src/features/compare/page/memory';
import { isOffered } from '../../../src/features/palette/run-command';
import { connectionId, tabId } from '../../../src/shared/ids';
import type { AppState } from '../../../src/shared/state';
import type { Tab, TabShows } from '../../../src/shared/state/tabs';
import { contextWith, leftSide, local, rightSide } from './context';

const left = { ...leftSide, connection: connectionId('c-local') };
const right = { ...rightSide, connection: connectionId('c-prod'), collection: 'orders_2023' };
const options = { filter: '{ status: "new" }', ignore: 'updatedAt', ignoreOrder: false, numbersByValue: true };

/** The tab of the comparison of orders, before its right side is chosen. */
const leftShows: TabShows = {
  kind: 'page',
  connection: left.connection,
  page: 'compare',
  title: 'Compare: orders',
  database: 'shop',
  of: ['shop.orders'],
};

describe('compare.show', () => {
  it('keeps the two sides, the filter, Ignore and the two options with the tab, and reads them back', () => {
    const choices = choicesOf({ left, right, options });
    expect(choices).toMatchObject({
      'right.collection': 'orders_2023',
      filter: '{ status: "new" }',
      ignoreOrder: 'false',
    });
    expect(keptOf(leftShows, choices)).toEqual({ left, right, options });
  });

  it('opens a tab with no memory on the collection it names, with the default options', () => {
    expect(leftOfShows(leftShows)).toEqual(left);
    expect(keptOf(leftShows, undefined)).toEqual({
      left,
      options: { filter: '', ignore: '', ignoreOrder: true, numbersByValue: true },
    });
  });
});

describe('compare.show', () => {
  function withActive(shows: TabShows): AppState {
    const { state } = contextWith('compare.show');
    const tab: Tab = { id: tabId('tab-1'), shows, lastActive: 0, loaded: true };
    const live = { ...state.connections.live, [local.id]: { state: 'connected' as const } };
    return {
      ...state,
      connections: { ...state.connections, live },
      nav: { ...state.nav, current: local.id },
      tabs: { ...state.tabs, tabs: [tab], active: tab.id },
    };
  }

  it('offers Compare with… in Go to on a collection tab, and Compare structure with… on a tab of a database', () => {
    const collection = withActive({ kind: 'collection', connection: local.id, database: 'shop', collection: 'orders' });
    expect(isOffered(collection, 'compare.show')).toBe(true);
    expect(isOffered(collection, 'structure.show')).toBe(true);
    const page = withActive({
      kind: 'page',
      connection: local.id,
      page: 'structure',
      title: 'Structure: shop',
      database: 'shop',
    });
    expect(isOffered(page, 'compare.show')).toBe(false);
    expect(isOffered(page, 'structure.show')).toBe(true);
    const home = withActive({ kind: 'page', connection: local.id, page: 'overview', title: 'Local' });
    expect(isOffered(home, 'structure.show')).toBe(false);
  });
});
