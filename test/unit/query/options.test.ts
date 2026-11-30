import { describe, expect, it } from 'vitest';
import * as drag from '../../../src/features/query/drag';
import { readQuery } from '../../../src/features/explain/run';
import { findOptions } from '../../../src/features/query/find-options';
import { visibleProjection } from '../../../src/features/query/project-visible';
import { checkedQuery, failureLine } from '../../../src/features/query/run';
import { emptyTexts, initialQuery, type QueryState } from '../../../src/features/query/types';
import { findOfTexts, queryJson, readQueryText, withFindLoaded } from '../../../src/features/saved-query/types';
import { columnsOfDocuments } from '../../../src/features/table/detect-columns';
import type { Document } from '../../../src/features/table/types';

const int = (value: number) => ({ $numberInt: String(value) });
const syntax = 'Invalid query syntax — check the highlighted field.';
const needsLocale = 'Collation needs a locale, e.g. { locale: "en", strength: 2 }';
const badHint = 'Hint must be the name of an index or its keys, e.g. { status: 1 }';

describe('query.find-options', () => {
  it('gives exactly the result of each example of the card', () => {
    expect(findOptions('', '')).toEqual({ ok: true, options: {} });
    expect(findOptions('{ locale: "it", strength: 1 }', '')).toEqual({
      ok: true,
      options: { collation: { locale: 'it', strength: int(1) } },
    });
    expect(findOptions('', 'status_1')).toEqual({ ok: true, options: { hint: 'status_1' } });
    expect(findOptions('', '"by status"')).toEqual({ ok: true, options: { hint: 'by status' } });
    expect(findOptions('', '{ status: 1 }')).toEqual({ ok: true, options: { hint: { status: int(1) } } });
    expect(findOptions('{ strength: 2 }', '')).toEqual({
      ok: false,
      faults: [{ field: 'collation', kind: 'collation', message: needsLocale }],
    });
    expect(findOptions('', '""')).toEqual({ ok: false, faults: [{ field: 'hint', kind: 'hint', message: badHint }] });
    expect(findOptions('{ locale: ', '')).toEqual({
      ok: false,
      faults: [{ field: 'collation', kind: 'syntax', message: syntax }],
    });
    expect(findOptions('', '{ status: ')).toEqual({
      ok: false,
      faults: [{ field: 'hint', kind: 'syntax', message: syntax }],
    });
  });

  it('refuses a collation without a locale before sending anything, and outlines Collation', () => {
    const checked = checkedQuery({ ...emptyTexts, filter: '{ name: "mario" }', collation: '{ strength: 2 }' }, 0);
    expect(checked).toEqual({ ok: false, code: 'query.run/collation', message: needsLocale, invalid: ['collation'] });
  });

  it('refuses a hint in quotes that is no name with its own code, and a fault of syntax with the others', () => {
    expect(checkedQuery({ ...emptyTexts, hint: "''" }, 0)).toMatchObject({ code: 'query.run/hint', invalid: ['hint'] });
    expect(checkedQuery({ ...emptyTexts, sort: '[1]', hint: '{ a: ' }, 0)).toMatchObject({
      code: 'query.run/syntax',
      invalid: ['sort', 'hint'],
    });
  });

  it('gives the query its collation and its hint, and none for empty texts', () => {
    const checked = checkedQuery(
      { ...emptyTexts, filter: '{ name: "mario" }', collation: '{ locale: "it", strength: 1 }', hint: 'by_city' },
      0,
    );
    expect(checked.ok && checked.query.options).toEqual({
      collation: { locale: 'it', strength: int(1) },
      hint: 'by_city',
    });
    const plain = checkedQuery(emptyTexts, 0);
    expect(plain.ok && plain.query.options).toEqual({});
  });

  it('explains a find with its collation and its hint, and marks Collation at fault', () => {
    const read = readQuery(
      { filter: '{ name: "mario" }', sort: '', projection: '', collation: '{ locale: "en" }', hint: 'by_city' },
      { now: 0 },
    );
    expect(read.ok && read.options).toEqual({ collation: { locale: 'en' }, hint: 'by_city' });
    expect(readQuery({ filter: '', sort: '', projection: '', collation: '{ strength: 2 }' }, { now: 0 })).toEqual({
      ok: false,
      field: 'collation',
      message: needsLocale,
    });
  });

  it('names the setting in the message of a query stopped at its time limit', () => {
    expect(failureLine({ code: 50, message: 'operation exceeded time limit' }, 60_000).message).toBe(
      'Stopped after 60 seconds, the time limit of the setting datardo.query.timeLimitSeconds. Raise it, or narrow the query.',
    );
  });
});

describe('saved-query.run', () => {
  const mario = {
    ...emptyTexts,
    filter: '{ name: "mario" }',
    collation: '{ locale: "it", strength: 1 }',
    hint: 'status_1',
  };

  it('keeps a find with its collation and its hint, and a find without them as before', () => {
    const find = findOfTexts(mario);
    expect(queryJson(find)).toEqual({
      kind: 'find',
      filter: '{ name: "mario" }',
      sort: '',
      projection: '',
      collation: '{ locale: "it", strength: 1 }',
      hint: 'status_1',
    });
    expect(queryJson(findOfTexts(emptyTexts))).toEqual({ kind: 'find', filter: '', sort: '', projection: '' });
    expect(readQueryText(queryJson(find))).toEqual(find);
  });

  it('fills Collation and Hint from a saved find and shows their row', () => {
    const loaded = withFindLoaded(initialQuery, findOfTexts(mario));
    expect(loaded.texts).toEqual(mario);
    expect(loaded.optionsOpen).toBe(true);
  });

  it('empties Collation and Hint for a find saved without them, and leaves their row as it was', () => {
    const before: QueryState = { ...initialQuery, texts: mario, optionsOpen: false };
    const loaded = withFindLoaded(before, { kind: 'find', filter: '{}', sort: '', projection: '' });
    expect([loaded.texts.collation, loaded.texts.hint, loaded.optionsOpen]).toEqual(['', '', false]);
  });
});

describe('query.project-visible', () => {
  const documents: Document[] = [
    {
      _id: int(1),
      name: 'mario',
      address: { city: 'Milano', zip: '20100', geo: [9.19, 45.46] },
      items: [{ sku: 'A1', qty: int(2), price: int(10) }],
      tags: ['red'],
    },
  ];
  const columns = columnsOfDocuments(documents, []);

  it('includes every column, none hidden or expanded', () => {
    expect(visibleProjection(columns, {})).toEqual({
      ok: true,
      text: '{ _id: 1, name: 1, address: 1, items: 1, tags: 1 }',
    });
  });

  it('ends with _id: 0 when the _id column is hidden', () => {
    expect(visibleProjection(columns, { hidden: ['_id', 'tags', 'items'] })).toEqual({
      ok: true,
      text: '{ name: 1, address: 1, _id: 0 }',
    });
  });

  it('includes the visible columns of an expanded column by their dotted paths', () => {
    const expanded = columnsOfDocuments(documents, ['address', 'items']);
    expect(visibleProjection(expanded, { hidden: ['address.zip', 'address.geo', 'tags', 'name'] })).toEqual({
      ok: true,
      text: '{ _id: 1, "address.city": 1, "items.sku": 1, "items.qty": 1, "items.price": 1 }',
    });
  });

  it('writes nothing and says so when every column is hidden', () => {
    expect(visibleProjection(columns, { hidden: ['_id', 'name', 'address', 'items', 'tags'] })).toEqual({
      ok: false,
      error: 'No column is visible: there is nothing to put into Project.',
    });
  });

  it('follows the order of the table', () => {
    expect(visibleProjection(columns, { order: ['tags', 'name'], hidden: ['address', 'items'] })).toEqual({
      ok: true,
      text: '{ tags: 1, name: 1, _id: 1 }',
    });
  });

  it('marks Project not applied after it is written, and not once Find ran it', () => {
    const written = visibleProjection(columns, { hidden: ['_id', 'tags', 'items'] });
    const project = written.ok ? written.text : '';
    const state: QueryState = { ...initialQuery, texts: { ...emptyTexts, project }, ran: emptyTexts };
    expect(drag.projectNotApplied(state)).toBe(true);
    expect(drag.projectNotApplied({ ...state, ran: state.texts })).toBe(false);
  });
});

describe('query.drag', () => {
  it('writes a drop on include in Project without running the query, and marks it not applied', () => {
    const dragged: drag.Dragged = { kind: 'header', field: 'total' };
    const [include] = drag.view({ dragged, texts: emptyTexts }).project;
    const result = include && drag.dropped(include, dragged, emptyTexts);
    expect(result).toEqual({ field: 'project', text: '{ total: 1 }', runs: false });
    const state: QueryState = { ...initialQuery, texts: { ...emptyTexts, project: '{ total: 1 }' }, ran: emptyTexts };
    expect(drag.projectNotApplied(state)).toBe(true);
    expect(drag.projectNotApplied({ ...state, ran: state.texts })).toBe(false);
  });

  it('writes a drop on remove of Project without running the query, marked while the documents had { total: 1 }', () => {
    const dragged: drag.Dragged = { kind: 'header', field: 'total' };
    const texts = { ...emptyTexts, project: '{ total: 1 }' };
    const [, , remove] = drag.view({ dragged, texts }).project;
    expect(remove && drag.dropped(remove, dragged, texts)).toEqual({ field: 'project', text: '', runs: false });
    expect(drag.projectNotApplied({ ...initialQuery, texts: emptyTexts, ran: texts })).toBe(true);
  });

  it('marks a projection not applied unless it is the one run, without the spaces around it', () => {
    const ran = { ...emptyTexts, project: '{ total: 1 }' };
    const marked = (project: string) =>
      drag.projectNotApplied({ ...initialQuery, texts: { ...emptyTexts, project }, ran });
    expect(marked('{ total: 1, name: 1 }')).toBe(true);
    expect(marked('')).toBe(true);
    expect(marked('  { total: 1 } ')).toBe(false);
  });

  it('marks nothing in Aggregate, which has no Project', () => {
    const state: QueryState = {
      ...initialQuery,
      mode: 'aggregate',
      texts: { ...emptyTexts, project: '{ total: 1 }' },
      ran: emptyTexts,
    };
    expect(drag.projectNotApplied(state)).toBe(false);
  });
});

describe('query.add-projection', () => {
  it('writes { email: 1 } from Project › include of the menu of the header email without running the query', () => {
    const dragged: drag.Dragged = { kind: 'header', field: 'email' };
    const [include] = drag.view({ dragged, texts: emptyTexts }).project;
    expect(include?.element).toBe('query.add-projection@query-bar');
    expect(include && drag.dropped(include, dragged, emptyTexts)).toEqual({
      field: 'project',
      text: '{ email: 1 }',
      runs: false,
    });
  });
});
