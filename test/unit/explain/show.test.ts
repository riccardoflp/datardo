import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import type { ExplainResult } from '../../../src/features/explain/run';
import { noteOf, view, type ExplainSectionState } from '../../../src/features/explain/show';

/** The results the core reads of the explains of these tests, by name (those of `explain.run`'s Rust tests). */
const results = JSON.parse(
  readFileSync(
    join(import.meta.dirname, '..', '..', '..', 'core', 'features', 'tests', 'fixtures', 'explain', 'results.json'),
    'utf8',
  ),
) as readonly { readonly name: string; readonly result: ExplainResult }[];

function resultOf(name: string): ExplainResult {
  const found = results.find((each) => each.name === name);
  if (found === undefined) {
    throw new Error(`No explain result named ${name}.`);
  }
  return found.result;
}

function stateOf(result: ExplainResult | undefined, overrides: Partial<ExplainSectionState> = {}): ExplainSectionState {
  return {
    kind: result?.kind ?? 'find',
    running: false,
    cancelled: false,
    raw: false,
    toggled: [],
    readOnly: false,
    view: false,
    ...(result === undefined ? {} : { result }),
    ...overrides,
  };
}

function shownOf(name: string, overrides: Partial<ExplainSectionState> = {}) {
  return view(stateOf(resultOf(name), overrides));
}

describe('explain.show', () => {
  it('shows COLLSCAN, the four numbers, the note, the suggested index and a plan of one row on a find without an index', () => {
    const shown = shownOf('find-collscan');
    expect(shown.title).toBe('Explain · find');
    expect(shown.summary?.verdict).toEqual([
      {
        text: 'COLLSCAN',
        tone: 'warning',
        icon: 'warning',
        hint: 'Every document of the collection is read: no index is used for the filter',
      },
    ]);
    expect(shown.summary?.numbers.map((number) => number.name)).toEqual([
      'returned',
      'keys examined',
      'documents examined',
      'time',
    ]);
    expect(shown.summary?.note).toBe('333 documents examined for each one returned.');
    expect(shown.summary?.suggestion).toMatchObject({ label: 'Suggested index:', keys: '{ status: 1 }' });
    expect(shown.summary?.winningPlan?.rows.map((row) => row.stage)).toEqual(['COLLSCAN']);
  });

  it('shows index status_1, no note and no suggestion, and FETCH with IXSCAN under it once the index exists', () => {
    const shown = shownOf('find-ixscan');
    expect(shown.summary?.verdict).toEqual([{ text: 'index status_1', tone: 'good', icon: 'check' }]);
    expect(shown.summary?.note).toBeUndefined();
    expect(shown.summary?.suggestion).toBeUndefined();
    const rows = shown.summary?.winningPlan?.rows ?? [];
    expect(rows.map((row) => [row.depth, row.stage, row.tone])).toEqual([
      [0, 'FETCH', 'plain'],
      [1, '└ IXSCAN', 'good'],
    ]);
    expect(rows[1]?.counts).toBe('120 out · 120 keys');
    expect(rows[1]?.details).toContain('indexName: "status_1"  keyPattern: { status: 1 }');
  });

  it('shows the numbers 3, 0, 1,000 and 7 ms and the note of the first worked example', () => {
    const shown = shownOf('find without index');
    expect(shown.summary?.numbers).toEqual([
      { value: '3', name: 'returned' },
      { value: '0', name: 'keys examined' },
      { value: '1,000', name: 'documents examined' },
      { value: '7 ms', name: 'time' },
    ]);
    expect(shown.summary?.note).toBe('333 documents examined for each one returned.');
  });

  it('shows the marks of the second worked example in order, and its three rows indented', () => {
    const shown = shownOf('find sorted in memory');
    expect(shown.summary?.verdict.map((mark) => mark.text)).toEqual([
      'index status_1',
      'in-memory sort',
      '1 rejected plan',
    ]);
    expect(shown.summary?.winningPlan?.rows.map((row) => [row.depth, row.stage])).toEqual([
      [0, 'SORT'],
      [1, '└ FETCH'],
      [2, '└ IXSCAN'],
    ]);
    expect(shown.summary?.suggestion?.keys).toBe('{ status: 1, createdAt: -1 }');
  });

  it('gives Create… the suggested keys in their order and directions, to start index.create', () => {
    const shown = shownOf('find sorted in memory');
    expect(shown.summary?.suggestion?.create).toEqual({
      label: 'Create…',
      hint: 'Open the index dialog with this index ready to create',
      feature: 'index.create',
      keys: [
        { field: 'status', direction: 1 },
        { field: 'createdAt', direction: -1 },
      ],
    });
  });

  it('shows the suggestion without Create… on a read-only connection and on a view', () => {
    const readOnly = shownOf('find-collscan', { readOnly: true });
    expect(readOnly.summary?.suggestion).toMatchObject({ keys: '{ status: 1 }' });
    expect(readOnly.summary?.suggestion?.create).toBeUndefined();
    const onView = shownOf('find-collscan', { view: true });
    expect(onView.summary?.suggestion?.create).toBeUndefined();
  });

  it('shows a pipeline with the plan of its query and the stages after it', () => {
    const shown = shownOf('aggregate-cursor');
    expect(shown.title).toBe('Explain · pipeline');
    expect(shown.summary?.winningPlan?.rows.map((row) => row.stage)).toEqual(['COLLSCAN']);
    expect(shown.summary?.stagesAfterQuery?.title).toBe('Pipeline stages after the query');
    expect(shown.summary?.stagesAfterQuery?.rows.map((row) => row.name)).toEqual(['$addFields', '$sort']);
    expect(shown.summary?.stagesAfterQuery?.rows[0]?.counts).toMatch(/^3 out · ~\d+ ms$/u);
  });

  it('marks each warning and each good one by an icon as well as by its tone', () => {
    const shown = shownOf('find sorted in memory');
    const marks = shown.summary?.verdict ?? [];
    const rows = shown.summary?.winningPlan?.rows ?? [];
    for (const each of [...marks, ...rows]) {
      expect(each.icon).toBe(each.tone === 'warning' ? 'warning' : each.tone === 'good' ? 'check' : undefined);
    }
    expect(rows.find((row) => row.stage === 'SORT')).toMatchObject({ tone: 'warning', icon: 'warning' });
  });

  it('shows the first stage plainly when there is neither a COLLSCAN nor an index', () => {
    const nothing = resultOf('nothing recognized');
    const eof = { stage: 'EOF', details: [], children: [] };
    const result = { ...nothing, summary: { ...nothing.summary, tree: eof } };
    expect(view(stateOf(result)).summary?.verdict).toEqual([{ text: 'EOF', tone: 'plain' }]);
  });

  it('writes the note of an explain with none returned, and none under ten times', () => {
    const { summary } = resultOf('find without index');
    expect(noteOf({ ...summary, numbers: { returned: 0, docsExamined: 1000 } })).toBe(
      '1,000 documents examined, none returned.',
    );
    expect(noteOf({ ...summary, numbers: { returned: 10, docsExamined: 99 } })).toBeUndefined();
    expect(noteOf({ ...summary, numbers: { returned: 10, docsExamined: 100 } })).toBe(
      '10 documents examined for each one returned.',
    );
    expect(noteOf({ ...summary, numbers: {} })).toBeUndefined();
  });

  it('shows Running explain… with Raw disabled while the explain runs', () => {
    const shown = view(stateOf(undefined, { running: true }));
    expect(shown).toMatchObject({ running: 'Running explain…', raw: { label: 'Raw', enabled: false } });
    expect(shown.summary).toBeUndefined();
  });

  it('shows the error in place of the summary, with Raw disabled', () => {
    const result = resultOf('find-collscan');
    const shown = view(stateOf(result, { error: 'unknown operator: $foo' }));
    expect(shown.message).toBe('unknown operator: $foo');
    expect(shown.summary).toBeUndefined();
    expect(shown.raw.enabled).toBe(false);
  });

  it('shows Cancelled and Run again after a cancel', () => {
    const shown = view(stateOf(undefined, { cancelled: true }));
    expect(shown.cancelled).toEqual({ text: 'Cancelled', runAgain: 'Run again', element: 'explain.run@query-bar' });
  });

  it('shows no verdict and no winning plan for an explain where nothing is recognized, and Raw shows it', () => {
    const shown = shownOf('nothing recognized');
    expect(shown.summary?.verdict).toEqual([]);
    expect(shown.summary?.winningPlan).toBeUndefined();
    expect(shown.raw).toEqual({ label: 'Raw', enabled: true, element: 'explain.raw@toolbar' });
    const raw = shownOf('nothing recognized', { raw: true });
    expect(raw.raw.label).toBe('Summary');
    expect(raw.summary).toBeUndefined();
    expect(raw.output?.rows.length).toBe(4);
  });

  it('shows the summary again, the same as before, after Raw and Summary', () => {
    const result = resultOf('find-ixscan-sort');
    const before = view(stateOf(result));
    expect(view(stateOf(result, { raw: true })).summary).toBeUndefined();
    expect(view(stateOf(result, { raw: false }))).toEqual(before);
  });
});
