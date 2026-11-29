/**
 * What the unit tests of the Pub/Sub area build their inputs from: the Redis connections Cache local (allows writes)
 * and Cache production (read-only), the MongoDB connection Local linked to Cache local with the channel prefix `app:`
 * and the namespace `tenant1`, Pub/Sub pages, messages, and the replies recorded from Redis 7.4. The core keeps the
 * list of a page (`core/features/src/pubsub/keep.rs`); here, the lists it sends are written whole.
 */
import type {
  EventRow,
  Kept,
  Message,
  OplogEvent,
  OplogLink,
  PubSubPage,
  Row,
} from '../../../src/features/pubsub/types';
import type { ConnectionView } from '../../../src/shared/connection';
import { connectionId } from '../../../src/shared/ids';
import { mongoConnection, redisConnection } from '../connection/context';

export { recordedReply } from '../console/context';

/** A message as it arrived, before the list numbers it; or the gap of a closed connection. */
export type Arrived =
  | {
      readonly kind: 'message';
      readonly receivedAt: number;
      readonly channel: Uint8Array;
      readonly pattern?: Uint8Array;
      readonly message: Uint8Array;
    }
  | { readonly kind: 'gap'; readonly from: number; readonly to: number };

/** The list of a page just opened. */
export const emptyKept: Kept = { listed: [], held: [], paused: false, dropped: 0, next: 1 };

/** A Pub/Sub page just opened: nothing subscribed, nothing listed. */
export function openedPage(connection: ConnectionView['id'], offsetMinutes: number): PubSubPage {
  return {
    connection,
    pageConnection: 'closed',
    subscriptions: [],
    kept: emptyKept,
    filter: { text: '' },
    nameKind: 'auto',
    tries: 0,
    selected: [],
    offsetMinutes,
  };
}

/** Cache local, which allows writes. */
export const cacheLocal: ConnectionView = redisConnection();

/** Cache production, which is read-only. */
export const cacheProduction: ConnectionView = redisConnection({
  id: connectionId('c-production'),
  name: 'Cache production',
  readOnly: true,
});

/** Local, a MongoDB connection linked to Cache local with the channel prefix `app:` and the namespace `tenant1`. */
export const local: ConnectionView = mongoConnection({
  publishesTo: cacheLocal.id,
  oplog: { prefix: 'app:', namespaces: ['tenant1'] },
});

/** The link of Local. */
export const appLink: OplogLink = { prefix: 'app:', namespaces: ['tenant1'] };

/** The test's time: 2025-11-17 17:20:00 UTC. */
export const now = 1_763_400_000_000;

/** The time zone of the tests: one hour east of UTC, so that `now` is 18:20:00 on the computer's clock. */
export const offset = 60;

/** Text as bytes. */
export function bytes(text: string): Uint8Array {
  return new TextEncoder().encode(text);
}

/** A page of Cache local just opened, changed by `overrides`. */
export function pageOf(overrides: Partial<PubSubPage> = {}, connection: ConnectionView = cacheLocal): PubSubPage {
  return { ...openedPage(connection.id, offset), ...overrides };
}

/** A message that arrived on `channel`, at `receivedAt`, maybe through a pattern. */
export function arrived(
  channel: string,
  message: string | Uint8Array,
  receivedAt = now,
  pattern?: string,
): Extract<Arrived, { kind: 'message' }> {
  return {
    kind: 'message',
    receivedAt,
    channel: bytes(channel),
    message: typeof message === 'string' ? bytes(message) : message,
    ...(pattern === undefined ? {} : { pattern: bytes(pattern) }),
  };
}

/** A numbered message. */
export function messageOf(number: number, channel: string, message: string | Uint8Array, receivedAt = now): Message {
  return { ...arrived(channel, message, receivedAt), number };
}

/** The list after these messages arrived, numbered on from `kept`, held while it is paused; no row is dropped. */
export function keptWith(messages: readonly Arrived[], kept: Kept = emptyKept): Kept {
  const rows = messages.map((each, index): Row => ({ ...each, number: kept.next + index }));
  return {
    ...kept,
    ...(kept.paused ? { held: [...kept.held, ...rows] } : { listed: [...kept.listed, ...rows] }),
    next: kept.next + messages.length,
  };
}

/** The row of an event of redis-oplog, with the messages that brought it. */
export function eventRowOf(event: OplogEvent, messages: readonly Message[]): EventRow {
  return { kind: 'event', number: messages[0]?.number ?? 0, event, messages };
}
