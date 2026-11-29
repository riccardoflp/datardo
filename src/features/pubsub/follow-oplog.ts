/**
 * Feature: pubsub.follow-oplog
 *
 * Opens the Pub/Sub page of the Redis connection a MongoDB connection is linked to, subscribed to the channels of its
 * redis-oplog events (the channel prefix followed by `*`), and shows each event with its operation, its collection and
 * its document: the writes made in Datardo and those of the Meteor apps, as they reach Redis. Allowed on read-only
 * connections: nothing is written. Started on the Redis page with `'off'`, it turns **Events of** off and keeps the
 * subscription and the messages.
 */
import type { ConnectionView } from '../../shared/connection';
import type { Json } from '../../shared/engine-request';
import { text } from './text';
import type { OplogLink } from './types';

function textField(value: Json | undefined, name: string): Json | undefined {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
    ? (value as { readonly [key: string]: Json })[name]
    : undefined;
}

/**
 * The link a MongoDB connection publishes with (`connection.link-redis`): its channel prefix and its namespaces, from
 * the redis-oplog options saved with it (`prefix`, `namespaces`, as Mongoster keeps them); undefined with no linked
 * connection.
 */
export function oplogLinkOf(connection: ConnectionView): OplogLink | undefined {
  if (connection.engine !== 'mongodb' || connection.publishesTo === undefined) {
    return undefined;
  }
  const prefix = textField(connection.oplog, 'prefix');
  const namespaces = textField(connection.oplog, 'namespaces');
  return {
    prefix: typeof prefix === 'string' ? prefix : '',
    namespaces: Array.isArray(namespaces) ? namespaces.filter((each) => typeof each === 'string') : [],
  };
}

/** The sentence over the list when the prefix is empty: the pattern `*` receives every message of the connection. */
export function noPrefixNotice(mongo: ConnectionView, redis: ConnectionView): string | undefined {
  return oplogLinkOf(mongo)?.prefix === '' ? text.show.noPrefix(mongo.name, redis.name) : undefined;
}
