/**
 * Feature: monitor.read-sharding
 *
 * The kind of server and, through a mongos, its shards, sharded collections, chunks, zones, balancer and the
 * migrations of the last 24 hours. The core reads it, step after step, as a continuing read
 * (`core/features/src/monitor/read_sharding.rs › next`), and keeps the cluster of the last full read, with which it
 * merges a read that is not full (rule 9); here is what it gives the Sharding section.
 */
import type { PartRead } from './parts/failure';
import type { ShardedCluster } from './parts/sharding-records';

/** What the server is, as `hello` and `shardingState` say. */
export type ShardingServer =
  | { readonly kind: 'mongos' }
  | { readonly kind: 'config-server'; readonly me?: string }
  | { readonly kind: 'shard-member'; readonly me?: string; readonly shard: string; readonly configServer?: string }
  | { readonly kind: 'replica-set'; readonly me?: string }
  | { readonly kind: 'standalone'; readonly me?: string };

/** What a read of the Sharding section gives: the kind of server, and through a mongos the cluster. */
export interface ShardingResult {
  readonly server?: PartRead<ShardingServer>;
  readonly cluster?: ShardedCluster;
}
