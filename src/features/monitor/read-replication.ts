/**
 * Feature: monitor.read-replication
 *
 * The kind of server, the members of its replica set with their configuration, and the size and window of the oplog.
 * The core reads `hello`, then on a replica set its members and its oplog, as a continuing read
 * (`core/features/src/monitor/read_replication.rs › next`); here is what it gives the Replication section.
 */
import type { Failure, PartRead } from './parts/failure';
import type { ReplicaMember } from './replication-lag';

/** What `hello` says the server is. */
export type ServerKind =
  | { readonly kind: 'mongos' }
  | { readonly kind: 'standalone'; readonly me?: string }
  | { readonly kind: 'replica-set'; readonly setName: string; readonly me?: string; readonly primary?: string };

/** The election settings of the configuration. */
export interface ElectionSettings {
  readonly timeoutMillis?: number;
  readonly heartbeatMillis?: number;
  readonly chainingAllowed?: boolean;
}

/** The size and the window of the oplog. */
export interface OplogWindow {
  readonly size?: number;
  readonly maxSize?: number;
  readonly count?: number;
  /** The times of the first and the last entry, in milliseconds since 1970. */
  readonly first?: number;
  readonly last?: number;
  /** The seconds between the first and the last entry's timestamps, 0 at least. */
  readonly windowSeconds?: number;
}

/** What the second step gives, on a replica set. */
export interface ReplicaSetRead {
  readonly setName: string;
  readonly me?: string;
  readonly primary?: string;
  readonly term?: number;
  readonly protocolVersion?: number;
  readonly election: ElectionSettings;
  readonly members: readonly ReplicaMember[];
  /** The failure of `replSetGetStatus`: the members are then those `hello` names. */
  readonly statusFailure?: Failure;
  readonly configFailure?: Failure;
  readonly oplog: PartRead<OplogWindow>;
}

/** What a read of the Replication section gives: the kind of server, and its replica set when it is one. */
export interface ReplicationResult {
  readonly server: PartRead<ServerKind>;
  readonly replicaSet?: ReplicaSetRead;
}
