import { describe, expect, it } from 'vitest';
import { exclusionOf, type ExclusionTarget } from '../../../src/features/tree/excluded';

/** The connection of the worked examples. */
const connection = { excluded: true, exclusions: ['archive', 'media.fs.files', 'shop.logs'] } as const;

describe('tree.excluded', () => {
  it('gives the worked examples', () => {
    const examples: readonly (readonly [ExclusionTarget, string])[] = [
      [{ kind: 'connection' }, 'own'],
      [{ kind: 'database', database: 'archive' }, 'own'],
      [{ kind: 'collection', database: 'archive', collection: 'old' }, 'with-database'],
      [{ kind: 'collection', database: 'shop', collection: 'logs' }, 'own'],
      [{ kind: 'collection', database: 'shop', collection: 'orders' }, 'not-excluded'],
      [{ kind: 'database', database: 'shop' }, 'not-excluded'],
      [{ kind: 'bucket', database: 'media', bucket: 'fs' }, 'own'],
      [{ kind: 'collection', database: 'media', collection: 'fs.files' }, 'own'],
      [{ kind: 'collection', database: 'media', collection: 'fs.chunks' }, 'not-excluded'],
    ];
    for (const [target, result] of examples) {
      expect(exclusionOf(connection, target), JSON.stringify(target)).toBe(result);
    }
    expect(exclusionOf({}, { kind: 'connection' })).toBe('not-excluded');
  });
});
