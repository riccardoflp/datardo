import { describe, expect, it } from 'vitest';
import type { FormatScope, KeptFormatting } from '../../../src/shared/formatting-rules';
import { rulesInOrder } from '../../../src/features/table/format-scopes';
import { tableFormat } from '../../../src/features/table/format-table';
import { condition, documents } from './formatting';

const orders = { connection: 'local', database: 'shop', collection: 'orders' };
const customers = { ...orders, collection: 'customers' };

/** A row rule `{}` of each color in each scope: the collection's red, the database's orange, the connection's yellow, everywhere's green. */
function kept(off: readonly FormatScope[] = []): KeptFormatting {
  return {
    global: [condition('g', '{}', 'green')],
    connections: {
      local: {
        rules: [condition('c', '{}', 'yellow')],
        databases: {
          shop: {
            rules: [condition('d', '{}', 'orange')],
            collections: { orders: { rules: [condition('o', '{}', 'red')], off } },
          },
        },
      },
    },
  };
}

const ids = (rules: KeptFormatting, where: typeof orders): string[] =>
  rulesInOrder(rules, where).rules.map((each) => `${each.scope}:${each.rule.id}`);

describe('table.format-scopes', () => {
  it('tries the collection, the database, the connection and everywhere in that order', () => {
    expect(ids(kept(), orders)).toEqual(['collection:o', 'database:d', 'connection:c', 'global:g']);
    expect(ids(kept(), customers)).toEqual(['database:d', 'connection:c', 'global:g']);
    expect(ids(kept(), { ...orders, connection: 'other' })).toEqual(['global:g']);
  });

  it("colors the row with the collection's rule, and with the database's when the collection leaves its own out", () => {
    const rowOf = (rules: KeptFormatting): string | undefined => {
      const inOrder = rulesInOrder(rules, orders).rules.map((each) => each.rule);
      return tableFormat(inOrder, documents('{ a: 1 }'), false, 0).documents[0]?.row?.color;
    };
    expect(rowOf(kept())).toBe('red');
    expect(rowOf(kept(['collection']))).toBe('orange');
    expect(rulesInOrder(kept(['collection']), orders).off).toEqual(['collection']);
  });

  it('leaves everywhere out of shop.orders only', () => {
    expect(ids(kept(['global']), orders)).toEqual(['collection:o', 'database:d', 'connection:c']);
    expect(ids(kept(['global']), customers)).toEqual(['database:d', 'connection:c', 'global:g']);
  });

  it('leaves out a rule whose id was seen in a nearer scope', () => {
    const twice: KeptFormatting = { ...kept(), global: [condition('o', '{}', 'blue'), condition('g', '{}', 'green')] };
    expect(ids(twice, orders)).toEqual(['collection:o', 'database:d', 'connection:c', 'global:g']);
  });
});
