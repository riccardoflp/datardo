/**
 * Feature: playground.sessions
 *
 * A script starts sessions and transactions as in mongosh, and what it leaves open is closed for it. The process of a
 * run asks the core for each session; the core keeps the driver's sessions (`core/features/src/playground/sessions.rs`)
 * and, with the book of `sessions/book.ts`, the writes of each transaction that wait for its commit, and the notes of
 * what was closed at the end. Ported from Mongoster's `src/playground/shell.ts` (`ShellSession`, `Shell.startSession`,
 * `Shell.closeSessions`, `transactionOptions`).
 */
import type { Json } from '../../shared/engine-request';
import { text } from './text';

export { aborted, closed, committed, emptyBook, ended, started, transactionStarted, written } from './sessions/book';

/** The error of `session.getDatabase(name)` with a name that is not a string; nothing when it is one. */
export function databaseNameProblem(name: Json | undefined): string | undefined {
  return typeof name === 'string' && name !== '' ? undefined : text.sessions.databaseName;
}

/** The error of `withTransaction(fn)` with a first argument that is not a function. */
export const callbackProblem: string = text.sessions.callback;

/** What a session shows as a result: `{ id, inTransaction, hasEnded }`. */
export function sessionValue(id: Json, inTransaction: boolean, hasEnded: boolean): Json {
  return { id, inTransaction, hasEnded };
}
