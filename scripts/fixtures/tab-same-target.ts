// Prints the keys the Rust tests of `tab.same-target` expect: node scripts/run-ts.mjs "$PWD" scripts/fixtures/tab-same-target.ts
/**
 * The keys of `targetKey` for one case of each kind, and `numberValue` of numbers written in many forms, as the
 * TypeScript gives them, so that `core/features/src/tab/same_target.rs` checks the same texts.
 */
import { numberValue, targetKey } from '../../src/features/tab/same-target';
import type { TabShows } from '../../src/shared/state/tabs';

const cases: readonly unknown[] = [
  { kind: 'app', page: 'connection-form', engine: 'redis' },
  { kind: 'app', page: 'connection-form', edits: 'c-1' },
  { kind: 'collection', connection: 'c"1', database: 'shop', collection: 'orders' },
  { kind: 'keys', connection: 'c-2', database: 0, separator: ':' },
  { kind: 'key', connection: 'c-2', database: 1, key: 'ab', separator: ':' },
  { kind: 'page', connection: 'c', page: 'compare', title: 'Compare', of: ['a', 'b'] },
  { kind: 'document', connection: 'c', database: 'd', collection: 'o', id: 'x', idJson: '{"b":1,"2":true,"a":[1.50]}' },
  { kind: 'document', connection: 'c', database: 'd', collection: 'o', id: 'x', idJson: 'not json' },
  { kind: 'playground', connection: 'c', title: 'P 1' },
];
for (const shows of cases) {
  console.log(targetKey(shows as TabShows));
}
const numbers = ['007.50', '-0', '-0.0', '+7', '', '.', '7.', ' 12 ', '-12.340', '7e0', '1e21', '0x10', 'x', '1.2.3'];
for (const written of numbers) {
  console.log(JSON.stringify(written), numberValue(written));
}
