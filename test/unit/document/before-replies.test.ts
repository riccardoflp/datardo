/**
 * What the writes of the document area say and do while the runner does not give them their replies (Q58, Q65): the
 * notification known before the write, the insert dialog drawn by the window from what its question carries, and the
 * lines whose words come from a reply, which wait for Q58.
 */
import { describe, expect, it } from 'vitest';
import { plan as editPlan } from '../../../src/features/document/inline-edit';
import { plan as insertPlan } from '../../../src/features/document/insert';
import { contextOn, int, local, planOf, questionOf, started } from './context';

describe('document.insert', () => {
  const context = contextOn('document.insert');

  it('carries the collection and Keep open for the dialog the window draws', () => {
    const dialog = questionOf(insertPlan(context, started({ text: '{ a: 1 }', keepOpen: true })));
    expect(dialog.element).toBe('document.insert@dialog');
    expect(dialog.about).toMatchObject({
      connection: local.id,
      database: 'shop',
      collection: 'people',
      keepOpen: true,
    });
  });

  it('says Inserted 1 document into people. for a document without _id, whose _id is in the reply', () => {
    const plan = planOf(insertPlan(context, started({}, { documents: '{ name: "Ada" }' })));
    expect(plan.after[0]).toEqual({ kind: 'notify', level: 'success', text: 'Inserted 1 document into people.' });
  });

  it('opens the dialog again after the insert with Keep open, with the text and the result', () => {
    const plan = planOf(insertPlan(context, started({}, { documents: '{ _id: 1 }', keepOpen: true })));
    expect(plan.after[2]).toMatchObject({
      kind: 'start',
      feature: 'document.insert',
      args: { text: '{ _id: 1 }', keepOpen: true, result: 'Inserted document 1 into people.' },
    });
  });

  it('opens the dialog again with the failure of the insert before it, and the text', () => {
    const dialog = questionOf(insertPlan(context, started({ text: '{ _id: 1 }', failure: 'E11000 duplicate key' })));
    expect(dialog.about).toMatchObject({ problem: 'E11000 duplicate key' });
    expect(dialog.fields[0]).toMatchObject({ default: '{ _id: 1 }' });
  });
});

describe('document.inline-edit', () => {
  it('takes the text the window sends with the start, as the value typed', () => {
    const answers = started(
      { id: int(7), path: 'qty', value: int(3), text: '5' },
      { current: { _id: int(7), qty: int(3) } },
    );
    const plan = planOf(editPlan(contextOn('document.inline-edit'), answers));
    expect(plan.steps[0]?.text).toBe('db.people.updateOne({ _id: 7, qty: 3 }, { $set: { qty: 5 } })');
  });

  it.todo('says The value changed again: refresh and try again. from the reply of a guarded update (Q58)');
});
