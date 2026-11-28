/**
 * Feature: monitor.replication-lag
 *
 * A member of a replica set, as the core pairs what the replica set reports about it (`replSetGetStatus`) with how it
 * is configured (`replSetGetConfig`), and says how far it is behind the primary
 * (`core/features/src/monitor/replication_lag.rs › members`).
 */
import type { Json } from '../../shared/engine-request';

/** One member of a replica set, as the Replication section shows it. */
export interface ReplicaMember {
  readonly id: number;
  readonly name: string;
  /** `PRIMARY`, `SECONDARY`, `ARBITER`, … or `?`. */
  readonly state: string;
  readonly healthy: boolean;
  /** Whether it is the server Datardo is connected to. */
  readonly self: boolean;
  readonly uptime?: number;
  /** When it last applied an operation, in milliseconds since 1970. */
  readonly lastApplied?: number;
  /** How far it is behind the primary, in seconds (glossary, "replication lag"). */
  readonly lagSeconds?: number;
  readonly lastHeartbeat?: number;
  readonly pingMs?: number;
  readonly syncSource?: string;
  readonly message?: string;
  readonly priority?: number;
  readonly votes?: number;
  readonly hidden: boolean;
  readonly arbiter: boolean;
  /** The delay on purpose, in seconds. */
  readonly delaySeconds?: number;
  /** The tags, as `[name, value]`. */
  readonly tags: readonly (readonly [string, string])[];
  /** `false` when it builds no index; absent otherwise. */
  readonly buildIndexes?: false;
  /** The member's entries of `replSetGetStatus`, `replSetGetConfig` or `hello`, for the inspector island. */
  readonly status?: Json;
  readonly config?: Json;
}
