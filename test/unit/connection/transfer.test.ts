import { describe, expect, it } from 'vitest';
import { view as menu } from '../../../src/features/connection/menu';
import type { ConnectionView } from '../../../src/shared/connection';
import { mongoConnection, redisConnection, stateWith } from './context';

const cache = redisConnection();

describe('connection.menu', () => {
  it('a MongoDB connection linked to Cache local offers Link and Unlink Cache local; a Redis one neither', () => {
    const linked = mongoConnection({ publishesTo: cache.id });
    const labels = (connection: ConnectionView) =>
      menu({ connections: stateWith([linked, cache]).connections, connection, place: 'home' }).entries.flatMap(
        (each) => (each.kind === 'item' ? [each.label] : []),
      );
    expect(labels(linked)).toEqual(expect.arrayContaining(['Link a Redis connection…', 'Unlink Cache local']));
    expect(labels(cache).filter((each) => each.includes('ink'))).toEqual([]);
  });
});
