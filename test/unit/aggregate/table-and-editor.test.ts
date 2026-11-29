/**
 * What the window draws between the table and the editor (where a condition is dropped), the marks of a card, what
 * the editor shows, and the suggestions while typing (those of `query.suggestions`, read with the kind of the stage).
 */
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { fieldsForStage, fieldsOfDocuments } from '../../../src/features/aggregate/autocomplete';
import { dropTarget } from '../../../src/features/aggregate/drop-condition';
import { view } from '../../../src/features/aggregate/show';
import { errorMark, isValidBody, view as marks } from '../../../src/features/aggregate/stage-marks';
import type { FieldHint } from '../../../src/features/query/field-hints';
import {
  suggestions,
  type SearchIndexHint,
  type Suggestions,
  type TextKind,
} from '../../../src/features/query/suggestions';
import type { Json } from '../../../src/shared/engine-request';
import { editorOf } from './context';
import { off, stage } from './stages';

describe('aggregate.drop-condition', () => {
  it('says where a drop adds the condition', () => {
    const editor = editorOf([stage('$match', '{}'), stage('$group', '{ _id: "$customer" }')]);
    expect(dropTarget(editor)).toBe('Drop to add the condition as a new $match after stage 2');
  });
});

describe('aggregate.stage-marks', () => {
  it('marks a name without $, and not with it', () => {
    expect(marks({ stages: [stage('match', '{}')] })[0]?.invalidName).toBe(true);
    expect(marks({ stages: [stage('$match', '{}')] })[0]?.invalidName).toBe(false);
  });

  it('marks a body that does not parse', () => {
    expect(isValidBody('{ a: 1')).toBe(false);
    expect(isValidBody('{ a: 1 }')).toBe(true);
    expect(marks({ stages: [stage('$match', '{ a: 1')] })[0]?.invalidBody).toBe(true);
  });

  it('shows writes on $merge, checked or not', () => {
    expect(marks({ stages: [off('$merge', '{ into: "x" }')] })[0]?.writes).toBe(true);
  });

  it('marks $vectorSearch after $match as must be first, and the run says why', () => {
    const editor = { stages: [stage('$match', '{}'), stage('$vectorSearch', '{}')] };
    expect(marks(editor)[1]).toMatchObject({ mustBeFirst: true, said: ['must be first'] });
    expect(errorMark(editor, {})).toEqual({
      stage: 1,
      message: '$vectorSearch must be the first stage of the pipeline',
    });
  });

  it('marks the card of the error and gives each mark its words', () => {
    const editor = {
      stages: [stage('$match', '{}'), off('$out', '"x"'), stage('$limit', '1')],
      error: { stage: 1, message: 'm' },
    };
    const said = marks(editor)[1]?.said ?? [];
    expect(said).toEqual(['writes', 'The last run stopped on this stage', 'disabled']);
  });
});

describe('aggregate.show', () => {
  it('shows the empty text and no card for a pipeline with no stages', () => {
    const drawn = view({ editor: editorOf([]), readOnly: false });
    expect(drawn.cards).toEqual([]);
    expect(drawn.empty?.text).toBe(
      'No stages: the pipeline returns the documents unchanged. Add a stage, paste a pipeline with "Edit as text", or drag a cell here.',
    );
    expect(drawn.empty?.add.element).toBe('aggregate.add-stage@empty-state');
  });

  it('marks the stage shown and dims the stages after it', () => {
    const drawn = view({
      editor: editorOf([stage('$match', '{}'), stage('$group', '{}'), stage('$sort', '{}')], 1),
      readOnly: false,
    });
    expect(drawn.line.text).toBe('Output of stage 2 ($group) · ');
    expect(drawn.cards[1]?.marks.shown).toBe(true);
    expect(drawn.cards[2]?.marks.dimmed).toBe(true);
  });

  it('does not offer Save as view on a read-only connection', () => {
    const elements = (readOnly: boolean): string[] =>
      view({ editor: editorOf([stage('$match', '{}')]), readOnly }).toolbar.map((each) => each.element);
    expect(elements(false)).toContain('aggregate.save-as-view@toolbar');
    expect(elements(true)).not.toContain('aggregate.save-as-view@toolbar');
    expect(elements(true)).toEqual([
      'aggregate.run@toolbar',
      'aggregate.edit-as-text@toolbar',
      'aggregate.clear@toolbar',
      'explain.show@query-bar',
      'codegen.show@query-bar',
      'aggregate.copy@toolbar',
    ]);
  });

  it('has a toolbar in two groups, each button with its icon', () => {
    const shown = view({ editor: editorOf([stage('$match', '{}')]), readOnly: false });
    expect(shown.toolbarGroups.map((group) => group.map((control) => [control.label, control.icon]))).toEqual([
      [
        ['Run', 'play'],
        ['Edit as text', 'json'],
        ['Clear', 'clear-all'],
      ],
      [
        ['Explain', 'telescope'],
        ['Code', 'code'],
        ['Copy', 'copy'],
        ['Save as view…', 'save-as'],
      ],
    ]);
    const asText = view({ editor: { ...editorOf([stage('$match', '{}')]), text: { value: '[]' } }, readOnly: false });
    expect(asText.toolbar[1]).toMatchObject({ label: 'Edit as stages', icon: 'json' });
    expect(shown.add).toMatchObject({ label: 'Add a stage at the end', icon: 'add' });
  });

  it('lays the cards one under the other in the query pane, the toolbar groups each on its line', () => {
    const editor = editorOf([stage('$match', '{}'), stage('$group', '{}'), stage('$sort', '{}')]);
    const shown = view({ editor, readOnly: false, side: true });
    expect([shown.side, shown.cards.length, shown.add?.label]).toEqual([true, 3, 'Add a stage at the end']);
    expect(shown.toolbarGroups.map((group) => group.length)).toEqual([3, 4]);
    expect(view({ editor, readOnly: false }).side).toBe(false);
  });

  it('gives each control a name a screen reader says, and sizes the cards', () => {
    const drawn = view({ editor: editorOf([stage('$match', '{}'), stage('$group', '{}')]), readOnly: false });
    expect(drawn.cards[1]?.show.label).toBe('Show the output up to this stage');
    expect(
      drawn.cards
        .flatMap((card) => [card.show, card.enabled, card.moveLeft, card.moveRight, card.remove, ...card.menu])
        .every((control) => control.label !== ''),
    ).toBe(true);
    expect(drawn.sizes).toEqual({ cardWidth: [280, 640], bodyHeight: 220 });
  });
});

const indexes: readonly SearchIndexHint[] = [
  { name: 'default', type: 'search' },
  { name: 'vec', type: 'vectorSearch' },
];

/** What the suggestions know of the collection: the fields to suggest, and its search indexes. */
interface Known {
  readonly fields: readonly FieldHint[];
  readonly searchIndexes: readonly SearchIndexHint[];
}

/** The suggestions at `|` in the body of the stage `stageName`, or in the whole pipeline; none when the list is empty. */
function suggested(text: string, stageName: string | undefined, known: Partial<Known> = {}): Suggestions | undefined {
  const cursor = text.indexOf('|');
  const kind: TextKind = stageName === undefined ? 'pipeline' : { stage: stageName };
  const found = suggestions(text.replace('|', ''), cursor, kind, { fields: [], searchIndexes: indexes, ...known });
  return found === undefined || found.items.length === 0 ? undefined : found;
}

function labels(text: string, stageName: string | undefined, known: Partial<Known> = {}): string[] {
  return (suggested(text, stageName, known)?.items ?? []).map((item) => item.label);
}

describe('aggregate.autocomplete', () => {
  it('suggests the accumulators in $group, and $sum inserts $sum: 1', () => {
    const found = suggested('{ _id: "$customer", total: { $| } }', '$group');
    expect(found?.items.slice(0, 4).map((item) => item.label)).toEqual(['$sum', '$avg', '$min', '$max']);
    expect(found?.items[0]).toMatchObject({ insert: '$sum: 1', cursor: 6 });
  });

  it('suggests the fields of the output in a $sort after a $group', () => {
    const output = JSON.parse(
      readFileSync(
        join(import.meta.dirname, '..', '..', 'fixtures', 'replies', 'mongodb-8.2-aggregate-group.json'),
        'utf8',
      ),
    ) as Json[];
    const fields = fieldsForStage(1, { upTo: 0, documents: output }, fieldsOfDocuments([{ status: 'paid' }]));
    expect(labels('{ | }', '$sort', { fields })).toEqual(['_id', 'quantity', 'orders']);
  });

  it('suggests the 28 stages in the text, and $lookup lands in the quotes of from', () => {
    const found = suggested('[ { $| } ]', undefined);
    expect(found?.items).toHaveLength(28);
    expect(found?.items[0]?.label).toBe('$match');
    const lookup = found?.items.find((item) => item.label === '$lookup');
    expect(lookup?.insert).toBe('$lookup: { from: "", localField: "", foreignField: "", as: "" }');
    expect(lookup?.cursor).toBe('$lookup: { from: "'.length);
  });

  it('suggests the values of whenMatched in $merge', () => {
    expect(labels('{ into: "totals", whenMatched: | }', '$merge')).toEqual([
      '"replace"',
      '"keepExisting"',
      '"merge"',
      '"fail"',
    ]);
  });

  it('suggests only the vector search indexes in $vectorSearch', () => {
    expect(labels('{ index: "|" }', '$vectorSearch')).toEqual(['"vec"']);
  });

  it('suggests nested fields with their types and shares in the first stage', () => {
    const fields = fieldsOfDocuments([{ address: { city: 'Rome' } }, { address: { city: 'Milan' } }, { name: 'x' }]);
    const found = suggested('{ addr| }', '$match', { fields });
    expect(found?.items.map((item) => [item.label, item.detail])).toEqual([
      ['address', 'object · 67%'],
      ['address.city', 'string'],
    ]);
  });

  it('suggests the fields of the collection when the output of the stage before is not in the table', () => {
    const collection = fieldsOfDocuments([{ status: 'paid' }]);
    expect(fieldsForStage(2, { upTo: 0, documents: [{ other: 1 }] }, collection)).toBe(collection);
    expect(fieldsForStage(1, { upTo: 0, documents: [] }, collection)).toBe(collection);
    expect(fieldsForStage(0, { upTo: 0, documents: [{ other: 1 }] }, collection)).toBe(collection);
  });

  it('opens no list in $limit, $skip, $count and $out', () => {
    for (const name of ['$limit', '$skip', '$count', '$out']) {
      expect(suggested('|', name), name).toBeUndefined();
      expect(suggested('"|"', name), name).toBeUndefined();
    }
  });

  it('suggests operators and stages without fields', () => {
    expect(labels('{ total: { $| } }', '$project')).toContain('$add');
    expect(labels('{ total: | }', '$project')).toContain('$$ROOT');
    expect(labels('[ { | } ]', undefined)).toHaveLength(28);
  });

  it('suggests nothing inside a comment', () => {
    expect(suggested('{ // a|\n }', '$match')).toBeUndefined();
  });

  it('suggests the arrays of numbers first for the path of $vectorSearch', () => {
    const fields = fieldsOfDocuments([{ title: 'a', embedding: [{ $numberDouble: '0.1' }, { $numberDouble: '0.2' }] }]);
    expect(labels('{ path: | }', '$vectorSearch', { fields })[0]).toBe('embedding');
  });
});
