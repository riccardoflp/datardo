/**
 * Feature: console.session
 *
 * The prompt of what the console's connection is in: which database, whether a transaction is open with which
 * commands queued. The core keeps the session (`core/features/src/console/session.rs`); the window draws its prompt.
 */
import { text } from './text';
import type { ConsoleSession } from './types';

/** The prompt: `db0>`, `db0 (MULTI, 2 queued)>`, `db0 (MULTI, rejected)>`. */
export function promptOf(session: ConsoleSession): string {
  const transaction = session.transaction;
  if (transaction === undefined) {
    return text.session.prompt(session.database);
  }
  return transaction.rejected
    ? text.session.rejected(session.database)
    : text.session.queued(session.database, transaction.queued.length);
}
