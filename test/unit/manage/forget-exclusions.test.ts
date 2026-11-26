/**
 * The exclusions from searches that follow a rename and go with a drop made from Datardo, beside the colors: the step
 * the plans of the drops end with.
 */
import { describe, expect, it } from 'vitest';
import { plan as dropCollection } from '../../../src/features/manage/drop-collection';
import { plan as dropDatabase } from '../../../src/features/manage/drop-database';
import { feature as dropBucket } from '../../../src/features/gridfs/drop-bucket';
import { contextOf, mongoConnection, stateWith } from '../connection/context';
import { planOf, started, stepTexts } from './harness';

const colored = mongoConnection({
  color: 'red',
  databaseColors: { shop: 'teal', crm: 'pink' },
  collectionColors: { 'shop.orders': '#1e90ff', 'shop.logs': 'teal' },
  exclusions: ['crm', 'crm.users', 'shop.fs.files', 'shop.logs'],
});

describe('manage.drop-collection', () => {
  const counted = { count: { logs: 0 }, indexes: { indexes: [{ name: '_id_' }], totals: {} } };
  const context = contextOf('manage.drop-collection', stateWith([colored]), {
    kind: 'connection',
    connection: colored.id,
  });

  it('ends with forget the color and the exclusion from searches of shop.logs, teal and excluded', () => {
    const dropped = planOf(
      dropCollection(context, started({ database: 'shop', collection: 'logs', view: false }, counted)),
    );
    expect(stepTexts(dropped)).toEqual([
      'db.logs.drop()',
      'forget the color and the exclusion from searches of shop.logs',
    ]);
  });

  it('names only the exclusion of a collection that has no color, and has one step without either', () => {
    const excluded = { ...colored, collectionColors: {}, exclusions: ['shop.logs'] };
    const alone = contextOf('manage.drop-collection', stateWith([excluded]), {
      kind: 'connection',
      connection: colored.id,
    });
    const dropped = planOf(
      dropCollection(alone, started({ database: 'shop', collection: 'logs', view: false }, counted)),
    );
    expect(stepTexts(dropped)).toEqual(['db.logs.drop()', 'forget the exclusion from searches of shop.logs']);
    const plain = planOf(
      dropCollection(alone, started({ database: 'shop', collection: 'users', view: false }, counted)),
    );
    expect(stepTexts(plain)).toEqual(['db.users.drop()']);
  });
});

describe('manage.drop-database', () => {
  it('ends with forget the colors and the exclusions from searches of shop and its collections', () => {
    const context = contextOf('manage.drop-database', stateWith([colored]), {
      kind: 'connection',
      connection: colored.id,
    });
    const collections = { buckets: [], entries: [{ name: 'orders', kind: 'collection', system: false }] };
    const dropped = planOf(dropDatabase(context, started({ database: 'shop' }, { collections })));
    expect(stepTexts(dropped)).toEqual([
      'db.getSiblingDB("shop").dropDatabase()',
      'forget the colors and the exclusions from searches of shop and its collections',
    ]);
  });
});

describe('gridfs.drop-bucket', () => {
  it('ends with forget the exclusion from searches of the GridFS bucket shop.fs', () => {
    const context = contextOf('gridfs.drop-bucket', stateWith([colored]), {
      kind: 'database',
      connection: colored.id,
      database: 'shop',
    });
    const dropped = planOf(
      dropBucket.plan(context, { args: { connection: colored.id, database: 'shop', bucket: 'fs' }, count: 2 }),
    );
    expect(stepTexts(dropped)).toEqual([
      'db.getCollection("fs.files").drop()',
      'db.getCollection("fs.chunks").drop()',
      'forget the exclusion from searches of the GridFS bucket shop.fs',
    ]);
  });
});
