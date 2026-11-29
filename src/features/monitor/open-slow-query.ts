/**
 * Feature: monitor.open-slow-query
 *
 * Whether a slow operation can be opened in its collection tab (**Open in collection**, **Explain**): a query of a
 * collection, not a command of `$cmd` nor an insert. The core plans the opening
 * (`core/features/src/monitor/open_slow_query.rs`). Ported from Mongoster's `src/shared/profile.ts › canOpen`.
 */
import { splitNamespace } from './parts/requests';

/** The kinds of operation that open in their collection. */
const openingKinds = new Set(['find', 'aggregate', 'count', 'distinct', 'findAndModify', 'update', 'delete']);

/** Whether an operation opens in its collection: a query on a collection whose name does not start with `$cmd`. */
export function canOpen(kind: string, namespace: string): boolean {
  const { collection } = splitNamespace(namespace);
  return openingKinds.has(kind) && collection !== '' && !collection.startsWith('$cmd');
}
