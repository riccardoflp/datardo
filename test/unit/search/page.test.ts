import { describe, expect, it } from 'vitest';
import {
  inputAfterAsk,
  inputChoices,
  inputJson,
  inputOf,
  keptInput,
  runOfTab,
} from '../../../src/features/search/model/page';
import { firstInput, type SearchInput } from '../../../src/features/search/types';
import type { Json } from '../../../src/shared/engine-request';
import { tabId } from '../../../src/shared/ids';
import { initialSearchState, reduceSearch } from '../../../src/shared/state/search';

const mario: SearchInput = { ...firstInput, text: 'mario', database: 'shop', collections: ['orders'], read: 1000 };

describe('search.show', () => {
  it('keeps the input of the page with the tab, as one choice, and reads it back made valid', () => {
    const choices = inputChoices(mario);
    expect(Object.keys(choices)).toEqual(['search']);
    expect(keptInput(choices)).toEqual(mario);
    expect(keptInput(undefined)).toEqual(firstInput);
    expect(keptInput({ search: 'not json' })).toEqual(firstInput);
    expect(inputOf({ text: 'x', read: 7, mode: 'other', collections: ['a'] })).toEqual({
      ...firstInput,
      text: 'x',
    });
  });

  it('sets the scope from a node of the tree without searching; an input from open_search searches', () => {
    expect(inputAfterAsk(firstInput, { scope: { database: 'shop', collections: ['orders'] } })).toEqual({
      input: { ...firstInput, database: 'shop', collections: ['orders'] },
      start: false,
    });
    expect(inputAfterAsk(mario, { scope: { database: 'crm', collections: [] } }).input).toMatchObject({
      text: 'mario',
      database: 'crm',
      collections: [],
    });
    expect(inputAfterAsk(firstInput, { input: inputJson(mario) })).toEqual({ input: mario, start: true });
    expect(inputAfterAsk(mario, null)).toEqual({ input: mario, start: false });
  });

  it('keeps the search of a tab in the app state, a collection apart, until the tab closes', () => {
    const tab = tabId('t1');
    const scan: Json = {
      collection: { database: 'shop', collection: 'orders', view: false },
      state: { kind: 'waiting' },
      read: 0,
      found: 0,
      results: [],
      ids: [],
    };
    const head: Json = { id: 1, text: 'mario', everyDatabase: false, state: 'searching', startedAt: 1000 };
    let state = reduceSearch(initialSearchState, {
      slice: 'search',
      type: 'run',
      tab,
      run: head,
      scans: [scan],
    });
    state = reduceSearch(state, {
      slice: 'search',
      type: 'scan',
      tab,
      index: 0,
      scan: { ...(scan as Readonly<Record<string, Json>>), read: 300, found: 2 },
    });
    expect(runOfTab(state.tabs[tab])?.scans[0]).toMatchObject({ read: 300, found: 2 });
    expect(runOfTab(state.tabs[tab])?.text).toBe('mario');
    state = reduceSearch(state, { slice: 'search', type: 'asked', tab, ask: { scope: { database: 'shop' } } });
    state = reduceSearch(state, { slice: 'search', type: 'asked', tab, ask: { scope: { database: 'crm' } } });
    expect(state.tabs[tab]?.ask?.number).toBe(2);
    state = reduceSearch(state, { slice: 'search', type: 'forgotten', tab });
    expect(state.tabs[tab]).toBeUndefined();
  });
});
