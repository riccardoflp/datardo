import { describe, expect, it } from 'vitest';
import { plan } from '../../../src/features/saved-query/run';
import { queryJson, savedRef } from '../../../src/features/saved-query/types';
import { tabId } from '../../../src/shared/ids';
import type { AppState } from '../../../src/shared/state';
import type { Tab } from '../../../src/shared/state/tabs';
import {
  answersWith,
  appArgs,
  appState,
  contextOn,
  find,
  inFolder,
  listOf,
  local,
  pipeline,
  planOf,
  stepTexts,
} from './harness';

function withTabs(tabs: readonly Tab[], active?: string): AppState {
  const state = appState();
  return { ...state, tabs: { ...state.tabs, tabs, ...(active === undefined ? {} : { active: tabId(active) }) } };
}

function collectionTab(id: string, collection = 'orders'): Tab {
  return {
    id: tabId(id),
    shows: { kind: 'collection', connection: local.id, database: 'shop', collection },
    lastActive: 1,
    loaded: true,
  };
}

const paidThisMonth = find('{ status: "paid" }', '{ createdAt: -1 }', '');

describe('saved-query.run', () => {
  it('replaces the filter, the sort and the projection of the tab with the three texts as saved, and runs the first page', () => {
    const context = contextOn('saved-query.run', undefined, withTabs([collectionTab('t1')], 't1'));
    const outcome = plan(context, answersWith({ query: queryJson(paidThisMonth), name: 'Paid this month' }));
    expect(stepTexts(outcome)).toEqual(['set the query of orders to "Paid this month"']);
    expect(appArgs(outcome, 'saved-query.load')).toEqual({
      connection: 'c-local',
      database: 'shop',
      collection: 'orders',
      tab: 't1',
      query: { kind: 'find', filter: '{ status: "paid" }', sort: '{ createdAt: -1 }', projection: '' },
    });
    // The window shows the query in the tab and runs its first page, as its run button does (`query.run`).
    expect(planOf(outcome).after).toEqual([]);
  });

  it('switches to the pipeline editor with its stages, disabled ones disabled, and runs the whole pipeline', () => {
    const stages = pipeline(['$match', '{}'], ['$sort', '{ a: 1 }', false]);
    const outcome = plan(
      contextOn('saved-query.run', undefined, withTabs([collectionTab('t1')], 't1')),
      answersWith({ query: queryJson(stages) }),
    );
    expect(stepTexts(outcome)).toEqual(['set the query of orders to aggregate $match']);
    // The window switches the tab to Aggregate with the whole pipeline shown, and runs it (`aggregate.run`).
    expect(appArgs(outcome, 'saved-query.load')['query']).toEqual(queryJson(stages));
  });

  it('leaves aggregate.run to hand a pipeline ending with $out to aggregate.write-output, and writes nothing itself', () => {
    const outcome = plan(contextOn('saved-query.run'), answersWith({ query: queryJson(pipeline(['$out', '"copy"'])) }));
    expect(planOf(outcome).steps.every((step) => step.kind === 'app')).toBe(true);
    expect(planOf(outcome).after).toEqual([]);
  });

  it('opens a tab of shop.orders when none is open, from Go to', () => {
    const outcome = plan(
      contextOn('saved-query.run', undefined, withTabs([collectionTab('t2', 'sales')], 't2')),
      answersWith({ query: queryJson(paidThisMonth) }),
    );
    // With no tab named, the main process opens the tab of shop.orders and loads the query there.
    expect(appArgs(outcome, 'saved-query.load')['tab']).toBeUndefined();
    expect(appArgs(outcome, 'saved-query.load')).toMatchObject({ database: 'shop', collection: 'orders' });
  });

  it('fills a filter that is not valid mongosh as it is: query.run marks it as invalid and sends nothing', () => {
    const outcome = plan(contextOn('saved-query.run'), answersWith({ query: queryJson(find('{ a: ')) }));
    expect(appArgs(outcome, 'saved-query.load')['query']).toMatchObject({ filter: '{ a: ' });
  });

  it('reads the query of a pin of a file in the folder from the list, and runs nothing when the file is gone', () => {
    const file = inFolder('Paid', 'paid.json');
    const answers = answersWith({ saved: savedRef(file) });
    expect(plan(contextOn('saved-query.run'), answers)).toMatchObject({ kind: 'read', need: { key: 'list' } });
    expect(stepTexts(plan(contextOn('saved-query.run'), { ...answers, list: listOf([file]) }))).toEqual([
      'set the query of orders to "Paid"',
    ]);
    expect(planOf(plan(contextOn('saved-query.run'), { ...answers, list: listOf([]) })).steps).toEqual([]);
  });
});
