/**
 * The document tab: what it shows of a document of `shop.orders` of Local, and of a new document written in it.
 */
import { describe, expect, it } from 'vitest';
import { documentTabText, newDocumentText, view, type DocumentTabState } from '../../../src/features/document/open';
import type { DocumentPlace } from '../../../src/features/document/types';
import type { Json } from '../../../src/shared/engine-request';
import { double, int, local, long, objectId } from './context';

const id = objectId('65f1c0de9a7b4e00012f3a2c');
const original: Json = { _id: id, status: 'new', qty: int(3), price: double('5.5'), big: long('7') };

describe('document.open', () => {
  const place: DocumentPlace = {
    connection: local.id,
    connectionName: 'Local',
    saved: true,
    readOnly: false,
    keepsUndo: true,
    database: 'shop',
    collection: 'orders',
    view: false,
  };
  const loadedText = documentTabText({ _id: id, total: long('9007199254740993'), at: { $date: { $numberLong: '0' } } });
  const state: DocumentTabState = {
    place,
    id,
    load: { kind: 'loaded', document: original },
    text: loadedText,
    loadedText,
    undoOff: false,
  };

  it('is titled with the _id in mongosh syntax and shows the document indented by two spaces', () => {
    const shown = view(state);
    expect(shown.title).toBe('ObjectId("65f1c0de9a7b4e00012f3a2c")');
    expect(shown.path).toEqual(['Local', 'shop', 'orders', 'ObjectId("65f1c0de9a7b4e00012f3a2c")']);
    expect(shown.body).toEqual({ kind: 'editor', text: loadedText, editable: true });
  });

  it('shows a Long beyond the safe integers as NumberLong("…") and a date as ISODate("…")', () => {
    expect(loadedText).toBe(
      '{\n  _id: ObjectId("65f1c0de9a7b4e00012f3a2c"),\n  total: NumberLong("9007199254740993"),\n  at: ISODate("1970-01-01T00:00:00.000Z")\n}',
    );
  });

  it('marks unsaved changes, enables Save, and asks before Revert drops them', () => {
    const shown = view({ ...state, text: `${loadedText} ` });
    expect(shown.unsaved).toBe(true);
    expect(shown.save).toMatchObject({ label: 'Save', enabled: true, element: 'document.save@toolbar', key: 'Ctrl+S' });
    expect(shown.revert.confirm).toEqual({
      text: 'Discard your changes to ObjectId("65f1c0de9a7b4e00012f3a2c")?',
      button: 'Discard',
    });
    expect(view(state).save.enabled).toBe(false);
  });

  it('cannot be typed in on a view or a read-only connection, with the reason on the Read-only mark', () => {
    const readOnly = view({
      ...state,
      place: { ...place, readOnly: true, connectionName: 'Production' },
      text: `${loadedText} `,
    });
    expect(readOnly.body).toMatchObject({ editable: false });
    expect(readOnly.save.enabled).toBe(false);
    expect(readOnly.revert.enabled).toBe(false);
    expect(readOnly.readOnly).toEqual({ label: 'Read-only', tooltip: 'The connection Production is read-only.' });
    expect(view({ ...state, place: { ...place, view: true } }).readOnly?.tooltip).toBe('Views are read-only.');
  });

  it('can be typed in again once the connection allows changes, without being opened again', () => {
    expect(view({ ...state, place: { ...place, readOnly: false } }).body).toMatchObject({ editable: true });
  });

  it('says the document no longer exists when it was deleted before the tab opened', () => {
    expect(view({ ...state, load: { kind: 'gone' } }).body).toEqual({
      kind: 'gone',
      text: 'This document no longer exists in shop.orders.',
    });
  });

  it("shows Loading…, and the server's message with Retry", () => {
    expect(view({ ...state, load: { kind: 'loading' } }).body).toEqual({ kind: 'loading', text: 'Loading…' });
    expect(view({ ...state, load: { kind: 'error', message: 'timed out' } }).body).toEqual({
      kind: 'error',
      text: 'timed out',
      retry: 'Retry',
    });
  });

  it('opens New document 1 with the text of the insert dialog, Insert in place of Save and no History', () => {
    const text = newDocumentText('{ name: "Ada" }');
    const shown = view({ place, number: 1, load: { kind: 'new' }, text, loadedText: text, undoOff: false });
    expect(shown.title).toBe('New document 1');
    expect(shown.body).toEqual({ kind: 'editor', text: '{ name: "Ada" }', editable: true });
    expect(shown.save).toMatchObject({ label: 'Insert', element: 'document.insert-from-tab@toolbar', enabled: true });
    expect(shown.history).toMatchObject({
      enabled: false,
      tooltip: 'Open a document of a collection first: a new document has no history yet.',
    });
    expect(newDocumentText()).toBe('{\n  \n}');
  });

  it('cuts a long _id at 60 characters in the title, and says beside Save that the undo history is off', () => {
    const longId = 'x'.repeat(80);
    expect(view({ ...state, id: longId }).title).toHaveLength(60);
    expect(view({ ...state, undoOff: true }).undoLine).toBe(
      "The undo history is off for this connection: this can't be undone.",
    );
  });
});
