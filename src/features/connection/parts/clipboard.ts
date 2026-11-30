/**
 * What the clipboard of connections holds (`connection.copy`, `connection.cut`), as the core remembers it under
 * `connection.copy`: a connection, and whether it was cut. The tree clipboard is apart (`tree.copy`).
 */
import type { ConnectionId } from '../../../shared/ids';
import type { RunnerState } from '../../../shared/state/runner';

/** The key the core remembers the clipboard of connections under (`state.runner.remembered`). */
export const connectionClipboardKey = 'connection.copy';

/** What the clipboard of connections holds. */
export interface ConnectionClipboard {
  readonly connection: ConnectionId;
  readonly cut: boolean;
}

/** What the clipboard of connections holds now; none before the first **Copy** or **Cut**, and after a move. */
export function connectionClipboardOf(runner: Pick<RunnerState, 'remembered'>): ConnectionClipboard | undefined {
  const held: unknown = runner.remembered[connectionClipboardKey];
  if (typeof held !== 'object' || held === null || Array.isArray(held)) {
    return undefined;
  }
  const { connection, cut } = held as Readonly<Record<string, unknown>>;
  return typeof connection === 'string' ? { connection: connection as ConnectionId, cut: cut === true } : undefined;
}
