import { describe, expect, it } from 'vitest';
import { databaseOfAddress, listDatabasesArgs } from '../../../src/features/tree/list-databases';
import { view as mongodbView } from '../../../src/features/tree/mongodb';
import { inputOf, linesOf, mongoConnection, stateOf } from './context';

describe('tree.list-databases', () => {
  it('a user who may not list the databases gets the database of the connection string', () => {
    expect(listDatabasesArgs(stateOf(), mongoConnection().id)).toEqual({ connection: 'c-local', fallback: 'app' });
  });

  it('with no database in the connection string, the database test', () => {
    const state = stateOf({ connections: [mongoConnection({ address: 'mongodb://db1:27017/?tls=true' })] });
    expect(listDatabasesArgs(state, mongoConnection().id)).toEqual({ connection: 'c-local', fallback: 'test' });
    expect(databaseOfAddress('mongodb+srv://ada@cluster0.example.net/shop%2Dprod?retryWrites=true')).toBe('shop-prod');
  });

  it('a deployment with no database gives an empty list, which the tree shows as No databases', () => {
    const input = inputOf({
      island: { mongodb: { databases: { kind: 'loaded', value: [] }, contents: {}, counts: {} } },
    });
    expect(linesOf(mongodbView(input, mongoConnection()))).toEqual(['No databases']);
  });
});
