/**
 * Feature: monitor.read-server-status
 *
 * What the Stats section shows of `serverStatus` (version, uptime, connections, operation counters, memory and
 * network), as the core reads it (`core/features/src/monitor/read_server_status.rs`).
 */

/** The counters of `opcounters`, in the order the tile writes them. */
export const operationCounters = ['query', 'insert', 'update', 'delete', 'getmore', 'command'] as const;

/** One counter of `opcounters`. */
export type OperationCounter = (typeof operationCounters)[number];

/** What the Stats section shows of the server. */
export interface ServerStatus {
  readonly host: string;
  readonly version: string;
  /** Seconds since the server started. */
  readonly uptime: number;
  readonly connections: { readonly current: number; readonly available: number; readonly totalCreated: number };
  readonly counters: Readonly<Record<OperationCounter, number>>;
  /** Resident and virtual megabytes, when the server reports `mem`. */
  readonly memory?: { readonly resident: number; readonly virtual: number };
  /** Bytes in and out and requests, when the server reports `network`. */
  readonly network?: { readonly bytesIn: number; readonly bytesOut: number; readonly requests: number };
  /** When it was read, in milliseconds since 1970. */
  readonly at: number;
}
