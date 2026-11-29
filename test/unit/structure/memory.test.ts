import { describe, expect, it } from 'vitest';
import { choicesOf, keptOf } from '../../../src/features/structure/model/memory';
import { view, type StructurePageState } from '../../../src/features/structure/show';
import { connectionId } from '../../../src/shared/ids';
import type { TabShows } from '../../../src/shared/state/tabs';
import { devShop, prodShop } from './build';

const shows: TabShows = {
  kind: 'page',
  connection: connectionId('c-dev'),
  page: 'structure',
  title: 'Structure: shop',
  database: 'shop',
};

const kept = {
  left: devShop,
  right: { connection: 'c-prod', database: 'shop_staging' },
  showAll: true,
  chip: 'only-left',
  folded: ['orders', 'users'],
  drops: true,
} as const;

describe('structure.show', () => {
  it('keeps the two sides, All, the chip, the folded groups and Include drops with the tab, and reads them back', () => {
    const choices = choicesOf(kept);
    expect(choices).toMatchObject({ 'right.database': 'shop_staging', folded: '["orders","users"]', drops: 'true' });
    expect(keptOf(shows, choices)).toEqual(kept);
    expect(keptOf(shows, undefined)).toEqual({ left: devShop, right: {}, showAll: false, folded: [], drops: false });
    expect(keptOf(shows, { folded: 'not a list' })?.folded).toEqual([]);
  });

  it('says how far the read is with the detail of its work in progress', () => {
    const state: StructurePageState = {
      left: devShop,
      right: prodShop,
      connections: [],
      comparing: true,
      progressText: 'Reading the structures… left 3 of 12 collections, right …',
      showAll: false,
      folded: [],
      drops: false,
      swapping: false,
    };
    expect(view(state).progress).toBe('Reading the structures… left 3 of 12 collections, right …');
  });
});
