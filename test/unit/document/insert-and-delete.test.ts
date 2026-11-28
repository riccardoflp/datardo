/**
 * Inserting documents from the insert dialog on `shop.people` of Local, with the replies of MongoDB 8.2 recorded in
 * `test/fixtures/replies`.
 */
import { describe, expect, it } from 'vitest';
import {
  afterReplies as insertAfterReplies,
  insertFailureNotice,
  insertFailureText,
  plan as insertPlan,
} from '../../../src/features/document/insert';
import { text } from '../../../src/features/document/text';
import {
  contextOn,
  double,
  int,
  local,
  long,
  objectId,
  planOf,
  production,
  questionOf,
  recorded,
  refusalOf,
  sentArguments,
  started,
  stepTexts,
} from './context';

const overLine = "This can't be undone: the undo history keeps operations of up to 10,000 documents.";

describe('document.insert', () => {
  const context = contextOn('document.insert');

  it('runs insertOne for { name: "Ada" } and says Inserted document ObjectId("…") into people.', () => {
    const plan = planOf(insertPlan(context, started({}, { documents: '{ name: "Ada" }' })));
    expect(stepTexts(plan)).toEqual(['db.people.insertOne({ name: "Ada" })']);
    expect(plan.danger).toEqual({ kind: 'none' });
    expect(insertAfterReplies(context, started({}), [recorded('insertOne')])).toEqual({
      kind: 'after',
      after: [
        {
          kind: 'notify',
          level: 'success',
          text: 'Inserted document ObjectId("6afe48bc6ece4e0d19cc4293") into people.',
        },
        { kind: 'refresh', connection: local.id },
      ],
    });
  });

  it('inserts [ { a: 1 }, { a: 2 } ] with one insertMany, and says so with the count', () => {
    const plan = planOf(insertPlan(context, started({}, { documents: '[ { a: 1 }, { a: 2 } ]' })));
    expect(stepTexts(plan)).toEqual(['db.people.insertMany([{ a: 1 }, { a: 2 }])']);
    expect(plan.title).toBe('Insert 2 documents');
    expect(text.insert.toInsert(2)).toBe('2 document(s) to insert');
    expect(text.insert.button(2)).toBe('Insert 2 documents');
    expect(insertAfterReplies(context, started({}), [recorded('insertMany')])).toMatchObject({
      after: [{ kind: 'notify', text: 'Inserted 2 documents into people.' }, { kind: 'refresh' }],
    });
  });

  it('inserts what Copy as gives with the same types', () => {
    const copied =
      '[\n  { _id: 1, l: NumberLong("9007199254740993"), d: Double(5) },\n  { "_id": { "$oid": "65f1c0de9a7b4e00012f3a2c" }, "i": { "$numberInt": "2" } }\n]';
    expect(sentArguments(planOf(insertPlan(context, started({}, { documents: copied }))))).toEqual([
      [
        { _id: int(1), l: long('9007199254740993'), d: double('5.0') },
        { _id: objectId('65f1c0de9a7b4e00012f3a2c'), i: int(2) },
      ],
    ]);
  });

  it('says the duplicate key error with the advice to remove _id, and Inserted 1 of 3 documents, then: …', () => {
    const error = 'E11000 duplicate key error collection: shop.people index: _id_ dup key: { _id: 1 }';
    expect(insertFailureText(1, 0, error)).toBe(`${error}. Remove _id to insert a copy with a new one.`);
    expect(insertFailureText(3, 1, error)).toBe(
      `Inserted 1 of 3 documents, then: ${error}. Remove _id to insert a copy with a new one.`,
    );
    expect(insertFailureNotice(planPlace(), 3, 1)).toBe('Inserted 1 of 3 documents into people.');
    expect(insertFailureNotice(planPlace(), 1, 0)).toBeUndefined();
    expect(insertFailureText(1, 0, 'E11000 duplicate key error collection: shop.people index: email_1 dup key')).toBe(
      'E11000 duplicate key error collection: shop.people index: email_1 dup key',
    );
  });

  it("opens the dialog with the text left in it, and asks again with the parser's message, keeping the text", () => {
    const first = questionOf(insertPlan(context, started({ text: '{ name: "Gr' })));
    expect(first.title).toBe('Insert into people');
    expect(first.fields[0]).toMatchObject({ key: 'documents', default: '{ name: "Gr' });
    const again = questionOf(insertPlan(context, started({}, { documents: '[]' })));
    expect(again.text).toBe('The array is empty: add the documents to insert');
    expect(again.fields[0]).toMatchObject({ default: '[]' });
  });

  it('is refused on a read-only connection and on a view, before the dialog opens', () => {
    const readOnly = contextOn('document.insert', { connection: production });
    expect(refusalOf(insertPlan(readOnly, started({})))).toEqual({
      code: 'document.insert/read-only',
      message: 'The connection Production is read-only.',
    });
    expect(refusalOf(insertPlan(context, started({ view: true }))).code).toBe('document.insert/view');
  });

  it('is in the undo history, keeping the _ids the documents carry, and publishes', () => {
    const plan = planOf(insertPlan(context, started({}, { documents: '[ { _id: 5 }, { a: 1 } ]' })));
    expect(plan.undo).toEqual({
      keeps: {
        kind: 'inserted',
        connection: local.id,
        database: 'shop',
        collection: 'people',
        ids: [int(5)],
        count: 2,
      },
    });
    expect(plan.publishes).toBe(true);
  });

  it('cannot be undone with 10,001 documents and the limit at 10,000, and says so before inserting', () => {
    const many = `[${Array.from({ length: 10_001 }, () => '{}').join(',')}]`;
    const limited = contextOn('document.insert', { settings: { 'datardo.undo.maxDocumentsPerOperation': 10_000 } });
    expect(planOf(insertPlan(limited, started({}, { documents: many }))).undo).toEqual({ cannot: overLine });
  });
});

/** The place `document.insert` writes to in these tests. */
function planPlace(): Parameters<typeof insertFailureNotice>[0] {
  return {
    connection: local.id,
    connectionName: 'Local',
    saved: true,
    readOnly: false,
    keepsUndo: true,
    database: 'shop',
    collection: 'people',
    view: false,
  };
}
