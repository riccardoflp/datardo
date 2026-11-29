/**
 * Feature: monitor.read-sharding-events
 *
 * The choices of **Show** of the recent events and an event of the cluster, as the core reads it from
 * `config.changelog` and `config.actionlog` (`core/features/src/monitor/read_sharding_events.rs`).
 */
import type { Json } from '../../shared/engine-request';

/** The choices of **Show**. */
export type EventScope = 'balancer' | 'every';

/** An event of the cluster. */
export interface ShardingEvent {
  readonly key: string;
  /** In milliseconds since 1970; 0 when the entry has none. */
  readonly time: number;
  readonly what: string;
  readonly namespace: string;
  readonly shard?: string;
  readonly summary: string;
  readonly failure: boolean;
  /** Whether it comes from `config.actionlog`. */
  readonly action: boolean;
  readonly entry: Json;
}
