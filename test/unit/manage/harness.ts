/**
 * What the unit tests of the manage area draw their sections from: the options `manage.read-options` gives for the
 * replies recorded from MongoDB 8.2.
 */
import type { CollectionOptions } from '../../../src/features/manage/read-options';

/**
 * What `manage.read-options` gives for the replies recorded from MongoDB 8.2
 * (`test/fixtures/replies/mongodb-8.2-manage-options-<name>.json`): the view `recent` on `orders` with its `$match`,
 * the collection `orders` with a validator, and a name that no longer exists.
 */
export function readOptions(name: 'view' | 'validator' | 'missing'): CollectionOptions {
  return recordedOptions[name];
}

const recordedOptions: Readonly<Record<'view' | 'validator' | 'missing', CollectionOptions>> = {
  view: { kind: 'found', type: 'view', options: { viewOn: 'orders', pipeline: [{ $match: { status: 'paid' } }] } },
  validator: {
    kind: 'found',
    type: 'collection',
    options: {
      validator: {
        createdAt: { $gte: { $date: { $numberLong: '1704067200000' } } },
        status: { $type: 'string' },
      },
    },
  },
  missing: { kind: 'not-found' },
};
