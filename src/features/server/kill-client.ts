/**
 * Feature: server.kill-client
 *
 * **Disconnect…** of a client of the server: the control of its row and why it is disabled. The core closes the
 * connection, `CLIENT KILL ID 42`, after a confirmation that says who the client is and what closing it does
 * (`core/features/src/server/kill_client.rs`). It cannot be undone. Built as Mongoster's kill of a server operation
 * (`src/monitor.ts › killOp`). It is not offered to an AI assistant.
 */
import type { ConnectionView } from '../../shared/connection';
import { runnerText } from '../runner/text';
import { text } from './text';
import { connectionTarget, startControl, type ServerControl } from './types';

/** What the confirmation says of the client: the fields of its row the page passes with **Disconnect…**. */
export interface ClientToKill {
  readonly id: string;
  readonly address?: string;
  readonly name?: string;
  readonly user?: string;
  readonly idleSeconds?: number;
  readonly command?: string;
  readonly flags?: string;
}

/** Why **Disconnect…** of a client is disabled, or `undefined` when it is enabled. */
export function disconnectDisabled(connection: ConnectionView, client: { readonly own: boolean }): string | undefined {
  if (connection.readOnly) {
    return runnerText.readOnly(connection.name);
  }
  return client.own ? text.kill.ownConnection : undefined;
}

/** **Disconnect…** of a client, at a place of the page, with the client's row as its arguments. */
export function disconnectControl(
  connection: ConnectionView,
  client: ClientToKill & { readonly own: boolean },
  on: { readonly element: string; readonly running: boolean },
): ServerControl {
  const { own: _own, ...row } = client;
  return startControl(text.clients.disconnect, on.element, 'server.kill-client', {
    target: connectionTarget(connection.id),
    args: { client: { ...row } },
    disabledBecause: disconnectDisabled(connection, client),
    busy: on.running,
  });
}
