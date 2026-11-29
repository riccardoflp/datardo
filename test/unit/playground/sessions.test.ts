import { describe, expect, it } from 'vitest';
import {
  aborted,
  callbackProblem,
  closed,
  committed,
  databaseNameProblem,
  emptyBook,
  ended,
  sessionValue,
  started,
  transactionStarted,
  written,
} from '../../../src/features/playground/sessions';
import type { PlaygroundWrite } from '../../../src/features/playground/writes';

function write(method: string, session?: number): PlaygroundWrite {
  return {
    database: 'shop',
    collection: method === 'insertOne' ? 'orders' : 'stock',
    method,
    arguments: [],
    ...(session === undefined ? {} : { session }),
  };
}

describe('playground.sessions', () => {
  it('refuses a database name that is not a string, and a callback that is not a function', () => {
    expect(databaseNameProblem(3)).toBe('getDatabase(): the database name is a string');
    expect(databaseNameProblem('shop')).toBeUndefined();
    expect(callbackProblem).toBe('withTransaction(): the first argument is a function');
  });

  it('shows a session as { id, inTransaction, hasEnded }', () => {
    expect(sessionValue({ id: 'x' }, false, true)).toEqual({ id: { id: 'x' }, inTransaction: false, hasEnded: true });
  });

  it('publishes nothing of an aborted transaction, and starts a retry over', () => {
    const first = started(emptyBook);
    const book = written(transactionStarted(first.book, first.id), write('insertOne', first.id)).book;
    expect(committed(aborted(book, first.id), first.id).publish).toEqual([]);
    expect(committed(transactionStarted(book, first.id), first.id).publish).toEqual([]);
  });

  it('publishes a write out of a transaction now', () => {
    expect(written(emptyBook, write('insertOne')).publishNow).toEqual(write('insertOne'));
  });

  it('leaves a session ended by the script out of the notes', () => {
    const first = started(emptyBook);
    expect(closed(ended(first.book, first.id), 'end').notes).toEqual([]);
  });
});
