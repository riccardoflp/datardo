/**
 * What the tests of the index area share: the list `index.list` gives for the replies recorded from MongoDB 8.2, and
 * its indexes.
 */
import type { IndexInfo, IndexList } from '../../../src/features/index/types';

/**
 * The list `index.list` gives for the replies recorded from MongoDB 8.2 (`test/fixtures/replies/mongodb-8.2-index-list.json`):
 * `_id_`, `email_1` (unique), `createdAt_1` (TTL 1 day), a text index with a weight of 3 on `body`, `status_1`
 * (hidden), `total_-1` (partial) and `name_1` (collation).
 */
export function recordedList(): IndexList {
  return list;
}

const list: IndexList = {
  indexes: [
    {
      name: '_id_',
      key: {
        _id: 1,
      },
      options: {
        v: 2,
      },
      size: 4096,
      uses: 0,
      since: 1795049805585,
      building: false,
    },
    {
      name: 'email_1',
      key: {
        email: 1,
      },
      options: {
        v: 2,
        unique: true,
      },
      size: 4096,
      uses: 1,
      since: 1795049805589,
      building: false,
    },
    {
      name: 'createdAt_1',
      key: {
        createdAt: 1,
      },
      options: {
        v: 2,
        expireAfterSeconds: 86400,
      },
      size: 4096,
      uses: 0,
      since: 1795049805594,
      building: false,
    },
    {
      name: 'title_text_body_text',
      key: {
        _fts: 'text',
        _ftsx: 1,
      },
      options: {
        v: 2,
        weights: {
          body: 3,
          title: 1,
        },
        default_language: 'english',
        language_override: 'language',
        textIndexVersion: 3,
      },
      size: 4096,
      uses: 0,
      since: 1795049805598,
      building: false,
    },
    {
      name: 'status_1',
      key: {
        status: 1,
      },
      options: {
        v: 2,
        hidden: true,
      },
      size: 4096,
      uses: 0,
      since: 1795049805602,
      building: false,
    },
    {
      name: 'total_-1',
      key: {
        total: -1,
      },
      options: {
        v: 2,
        partialFilterExpression: {
          status: 'paid',
        },
      },
      size: 4096,
      uses: 0,
      since: 1795049805607,
      building: false,
    },
    {
      name: 'name_1',
      key: {
        name: 1,
      },
      options: {
        v: 2,
        collation: {
          locale: 'en',
          caseLevel: false,
          caseFirst: 'off',
          strength: 2,
          numericOrdering: false,
          alternate: 'non-ignorable',
          maxVariable: 'punct',
          normalization: false,
          backwards: false,
          version: '57.1',
        },
      },
      size: 4096,
      uses: 0,
      since: 1795049805611,
      building: false,
    },
  ],
  totals: {
    documents: 2,
    dataSize: 240,
    indexSize: 28672,
  },
};

/** An index of the recorded list. */
export function recordedIndex(name: string): IndexInfo {
  const index = recordedList().indexes.find((each) => each.name === name);
  if (index === undefined) {
    throw new Error(`No recorded index ${name}.`);
  }
  return index;
}
