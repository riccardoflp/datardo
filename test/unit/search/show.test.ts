import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { searchStart, view, type SearchPageState } from '../../../src/features/search/show';
import { firstInput, type SearchInput, type SearchRun } from '../../../src/features/search/types';
import { int, local } from './context';

/** The runs of the search the core sent to the page in each test, in order (`search.scan`, which the core runs). */
const runs = JSON.parse(readFileSync(join(import.meta.dirname, 'runs.json'), 'utf8')) as Readonly<
  Record<string, readonly SearchRun[]>
>;
const taken = new Map<string, number>();

/** The next run of the search of the current test. */
function recordedRun(): SearchRun {
  const name = (expect.getState().currentTestName ?? '').replace(/^search\.show > /u, '');
  const index = taken.get(name) ?? 0;
  taken.set(name, index + 1);
  const run = runs[name]?.[index];
  if (run === undefined) {
    throw new Error(`No run ${String(index)} of the test ${name} in runs.json.`);
  }
  return run;
}

function page(input: SearchInput, run?: SearchRun): SearchPageState {
  return {
    connection: local.id,
    input,
    databases: ['crm', 'shop'],
    collections: [
      { name: 'orders', view: false },
      { name: 'recent', view: true },
    ],
    readOnly: false,
    ...(run === undefined ? {} : { run }),
    folded: [],
  };
}

const typed: SearchInput = { ...firstInput, text: 'mario', database: 'shop' };

describe('search.show', () => {
  it('says Type something to search. for a blank text, and the engine error for ( [ in Regex mode, reading nothing', () => {
    expect(searchStart({ ...firstInput, text: '   ' })).toEqual({
      kind: 'error',
      message: 'Type something to search.',
    });
    expect(searchStart({ ...firstInput, text: '([', mode: 'regex' })).toEqual({
      kind: 'error',
      message: 'Invalid regular expression: /([/: Unterminated character class',
    });
    expect(view({ ...page(firstInput), error: 'Type something to search.' }).error).toBe('Type something to search.');
  });

  it('lists 50 of 62 matching documents, then +12 more documents — Open in collection', () => {
    const [group] = view(page(typed, recordedRun())).groups;
    expect(group?.items).toHaveLength(50);
    expect(group?.head).toEqual(['62 documents']);
    expect(group?.more?.text).toBe('+12 more documents — ');
    expect(group?.more?.open).toMatchObject({ label: 'Open in collection', element: 'search.open-in-collection@list' });
    expect(group?.open?.tooltip).toBe('Open shop.orders filtered on the matching documents (up to 1,000)');
  });

  it('lists 5 lines of a document with 8 matches and +3 more matches in this document', () => {
    const [item] = view(page(typed, recordedRun())).groups[0]?.items ?? [];
    expect(item?.lines).toHaveLength(5);
    expect(item?.moreMatches).toBe('+3 more matches in this document');
  });

  it('says 14 collections (5 read) and stopped after Esc, and keeps the groups found', () => {
    const shown = view(page(typed, recordedRun()));
    expect(shown.optionsRow.summary).toBe(
      '14 collections (5 read) · 50 documents read · 10 documents found in 1 collection · 2.4 s · stopped',
    );
    expect(shown.groups.map((group) => group.name)).toEqual(['c00']);
    expect(shown.searchRow.button).toEqual({ label: 'Search', stops: false });
  });

  it('says No document contains “zzz”. at the end, and in the collections read when stopped', () => {
    const input = { ...typed, text: 'zzz' };
    expect(view(page(input, recordedRun())).empty).toBe('No document contains “zzz”.');
    expect(view(page(input, recordedRun())).empty).toBe('No document contains “zzz” in the collections read.');
  });

  it('counts a collection that cannot be read as 1 not readable and shows its message in its group', () => {
    const shown = view(page(typed, recordedRun()));
    expect(shown.optionsRow.summary).toContain('1 not readable');
    expect(shown.groups[0]?.head).toEqual(['not authorized on shop to execute command { find: "secret" }']);
    expect(shown.groups[1]?.head).toEqual(['2 documents']);
  });

  it('ends its summary with 2 excluded · 0.4 s when the exclusions of Local left 2 out', () => {
    expect(view(page(typed, recordedRun())).optionsRow.summary).toBe(
      '1 collection · 3 documents read · 2 excluded · 0.4 s · done',
    );
    expect(view(page(typed, recordedRun())).optionsRow.summary).not.toContain('excluded');
  });

  it('disables Views while collections are ticked', () => {
    expect(view(page({ ...typed, collections: ['recent'] })).optionsRow.views.enabled).toBe(false);
    expect(view(page(typed)).optionsRow.views.enabled).toBe(true);
  });

  it('shows a document in the inspector island on selection, and opens it read-only from a view', () => {
    const [item] = view(page(typed, recordedRun())).groups[0]?.items ?? [];
    expect(item?.inspect).toEqual({
      feature: 'document.inspect',
      args: { connection: local.id, database: 'shop', collection: 'recent', id: int(0), view: true },
    });
    expect(item?.open.args).toMatchObject({ readOnly: true });
    expect(item?.copy.element).toBe('search.copy-id@list');
    expect(item?.menu.open.element).toBe('search.open-in-collection@item-menu');
  });

  it('shows reading… with the documents read and the estimated count while a collection is read', () => {
    const shown = view(page(typed, recordedRun()));
    expect(shown.groups[0]?.head).toEqual(['1 document', 'reading… 1,200 / 50,000']);
    expect(shown.searchRow.button).toEqual({ label: 'Stop', stops: true });
  });

  it('shows the text, the mode, the scope and the options of a restored tab, with no results', () => {
    const restored = view(page({ ...typed, mode: 'regex', matchCase: true, read: 1000 }));
    expect(restored.searchRow.text).toEqual({
      value: 'mario',
      placeholder: '^mario|rossi$  or  /^ma/i  —  Enter searches',
      focused: true,
    });
    expect(restored.scopeRow.in.value).toBe('shop');
    expect(restored.optionsRow.read.value).toBe(1000);
    expect(restored.optionsRow.summary).toBeUndefined();
    expect(restored.groups).toEqual([]);
  });

  it('lists Every database and the databases in In, and All collections and the collections of shop', () => {
    const shown = view(page(typed)).scopeRow;
    expect(shown.in.choices.map((choice) => choice.label)).toEqual(['Every database', 'crm', 'shop']);
    expect(shown.collections?.choices.map((choice) => `${choice.label}${choice.ticked ? ' ✓' : ''}`)).toEqual([
      'All collections ✓',
      'orders',
      'recent',
    ]);
    expect(view(page(firstInput)).scopeRow.collections).toBeUndefined();
  });

  it('names the groups database.collection when In is Every database', () => {
    const input = { ...firstInput, text: 'mario' };
    expect(view(page(input, recordedRun())).groups[0]?.name).toBe('shop.orders');
  });
});
