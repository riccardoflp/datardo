/**
 * The sharded cluster as `monitor.read-sharding` reads it through a mongos (its rules 1 to 8, in
 * `core/features/src/monitor/parts/sharding_records.rs`): the balancer, the migrations of the last 24 hours, the
 * routers, the shards, the sharded collections with their chunks, data and zones, and the parts that could not be
 * read; and the replica set and the members of a shard's host, which the tiles show.
 */
import type { Json } from '../../../shared/engine-request';

/** The balancer of the cluster (glossary, "balancer"). */
export interface BalancerState {
  /** `full`, `off`, or the server's own word; absent when neither the status nor the settings say it. */
  readonly mode?: string;
  readonly inRound?: boolean;
  readonly rounds?: number;
  readonly window?: { readonly start: string; readonly stop: string };
  readonly chunkSizeMb?: number;
  /** Whether the balancer waits for secondaries, when the settings say it. */
  readonly secondaryThrottle?: boolean;
  readonly settings?: Json;
}

/** The data of a collection on one shard. */
export interface ShardData {
  readonly shard: string;
  readonly size: number;
  readonly count: number;
}

/** A zone range of a sharded collection, its bounds in mongosh syntax. */
export interface ZoneRange {
  readonly zone: string;
  readonly min: string;
  readonly max: string;
}

/** The balancer's verdict on a collection, from `balancerCollectionStatus`. */
export interface BalancerVerdict {
  readonly compliant: boolean;
  readonly violation?: string;
}

/** A sharded collection. */
export interface ShardedCollection {
  readonly namespace: string;
  /** The shard key in mongosh syntax: `{ customerId: 1, _id: "hashed" }`. */
  readonly key: string;
  readonly unique: boolean;
  /** Whether the balancer may move its chunks: on unless `noBalance` is true. */
  readonly balancing: boolean;
  /** The chunks per shard, in the order the shards appear. */
  readonly chunks: readonly (readonly [string, number])[];
  readonly totalChunks: number;
  readonly jumbo: number;
  readonly data?: readonly ShardData[];
  readonly zones: readonly ZoneRange[];
  readonly verdict?: BalancerVerdict;
  /** Its document of `config.collections`. */
  readonly record: Json;
}

/** A shard of the cluster (glossary, "shard"). */
export interface Shard {
  readonly name: string;
  readonly host: string;
  readonly replicaSet?: string;
  readonly members: readonly string[];
  readonly state?: number;
  readonly draining: boolean;
  readonly zones: readonly string[];
  readonly chunks?: number;
  /** The sums of the sharded collections' data on it; absent when no collection's data was read. */
  readonly dataSize?: number;
  readonly documents?: number;
  readonly primaryOf: readonly string[];
  readonly record: Json;
}

/** The sharded cluster behind a mongos. */
export interface ShardedCluster {
  readonly version?: string;
  readonly configServer?: string;
  readonly balancer?: BalancerState;
  readonly migrations?: { readonly done: number; readonly failed: number; readonly failedRounds: number };
  readonly routers?: { readonly active: number; readonly total: number };
  readonly shards?: readonly Shard[];
  readonly collections?: readonly ShardedCollection[];
  readonly zones: readonly string[];
  /** The parts that could not be read, as `<part> (<what>): <the server's message>`. */
  readonly errors: readonly string[];
  /** Set when the data per shard is of the first 100 collections only. */
  readonly dataLimitedTo?: number;
}

/** The replica set and the members of a shard's host: `rs0/a:27018,b:27018`, or `a:27018` alone. */
export function shardHost(host: string): { readonly replicaSet?: string; readonly members: readonly string[] } {
  const slash = host.indexOf('/');
  const list = slash >= 0 ? host.slice(slash + 1) : host;
  const members = list.split(',').filter((member) => member !== '');
  return slash >= 0 ? { replicaSet: host.slice(0, slash), members } : { members };
}
