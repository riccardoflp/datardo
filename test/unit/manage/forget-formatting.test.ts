/**
 * The formatting rules of collections that follow a rename and go with a drop made from Datardo, and those of a
 * connection that go with its removal (M41): the steps of the plans.
 */
import { describe, expect, it } from 'vitest';
import { plan as dropCollection } from '../../../src/features/manage/drop-collection';
import { withCollectionRules } from '../../../src/features/table/format-scopes';
import { noFormatting, type FormatRule, type KeptFormatting } from '../../../src/shared/formatting-rules';
import type { AppState } from '../../../src/shared/state';
import { contextOf, mongoConnection, stateWith } from '../connection/context';
import { planOf, started, stepTexts } from './harness';

const local = mongoConnection();
const rule: FormatRule = { id: 'r1', condition: '{ status: "failed" }', color: 'red' };
const at = (database: string, collection: string) => ({ connection: 'c-local', database, collection });

/** Rules on shop.orders, shop.fs.files, shop.logs and crm.users of Local, and on shop.orders of Staging. */
const kept: KeptFormatting = [
  at('shop', 'orders'),
  at('shop', 'fs.files'),
  at('shop', 'logs'),
  at('crm', 'users'),
  { connection: 'c-staging', database: 'shop', collection: 'orders' },
].reduce((each, where) => withCollectionRules(each, where, [rule]), noFormatting);

function stateWithRules(): AppState {
  const state = stateWith([local]);
  return { ...state, table: { ...state.table, formatting: { hidden: false, ...kept } } };
}

describe('manage.drop-collection', () => {
  const counted = { count: { orders: 0 }, indexes: { indexes: [{ name: '_id_' }], totals: {} } };
  const context = () =>
    contextOf('manage.drop-collection', stateWithRules(), { kind: 'connection', connection: local.id });

  it('ends with forget the formatting rules of shop.orders', () => {
    const dropped = planOf(
      dropCollection(context(), started({ database: 'shop', collection: 'orders', view: false }, counted)),
    );
    expect(stepTexts(dropped)).toEqual(['db.orders.drop()', 'forget the formatting rules of shop.orders']);
  });
});
