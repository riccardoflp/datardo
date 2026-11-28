/**
 * What the unit tests of the MCP server's area build their inputs from: the app's state with the connections Local
 * (MongoDB) and Cache local (Redis), both connected, the settings given and the server's state, and the replies of
 * requests that failed.
 */
import type { ConnectionView } from '../../../src/shared/connection';
import type { Json } from '../../../src/shared/engine-request';
import type { AppState } from '../../../src/shared/state';
import type { McpServerState } from '../../../src/shared/state/mcp';
import { mongoConnection, redisConnection, stateWith } from '../connection/context';

/** Local: a MongoDB connection. */
export const local: ConnectionView = mongoConnection();

/** Cache local: a Redis connection. */
export const cache: ConnectionView = redisConnection();

/** What a state is made with. */
export interface StateOptions {
  readonly settings?: Readonly<Record<string, Json>>;
  readonly server?: McpServerState;
  readonly warnedPorts?: readonly number[];
  readonly connections?: readonly ConnectionView[];
  readonly connected?: boolean;
}

/** The app's state with Local and Cache local connected, the settings given, and the server's state. */
export function mcpState(options: StateOptions = {}): AppState {
  const connections = options.connections ?? [local, cache];
  const state = stateWith(
    connections,
    options.connected === false ? {} : Object.fromEntries(connections.map((each) => [each.id, 'connected'])),
  );
  const withSettings: AppState = { ...state, settings: { ...state.settings, stored: { ...options.settings } } };
  return {
    ...withSettings,
    mcp: { server: options.server ?? { kind: 'off' }, warnedPorts: options.warnedPorts ?? [] },
  };
}

/** A failed reply, as the main process gives it for a request that failed. */
export function failed(message: string, code?: number): { kind: 'error'; message: string; code?: number } {
  return { kind: 'error', message, ...(code === undefined ? {} : { code }) };
}
