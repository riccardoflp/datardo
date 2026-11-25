// Writes the JSON fixtures of the Rust aggregate tests: node scripts/run-ts.mjs "$PWD" scripts/fixtures/aggregate.ts core/features/tests/fixtures/aggregate
/**
 * Writes the fixtures of the Rust port of `src/features/aggregate`: texts read as mongosh values (or why not, and
 * where) with each value written in the three layouts, the scan of texts at cursors, and the fields of documents, as
 * TypeScript does them.
 */
import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { scan } from '../../src/features/aggregate/complete/scan';
import { fieldsOfDocuments } from '../../src/features/aggregate/complete/fields';
import { formattedValue } from '../../src/features/aggregate/mongosh/format';
import { parsedValue } from '../../src/features/aggregate/mongosh/parse';

const out = process.argv[process.argv.length - 1] ?? '.';
const now = Date.UTC(2026, 10, 18, 9);
const newId = (): string => '65f1c0de65f1c0de65f1c0de';

const texts = [
  '{}',
  '[]',
  '{ status: "paid" }',
  '{ \'single\': \'quoted\', "double": "q" }',
  '{ a: 1, b: -2, c: 3.5, d: 1e3, e: 0x1F, f: .5, g: +7, h: 2147483648, i: 9223372036854775808 }',
  '{ a: Infinity, b: -Infinity, c: NaN, d: -0 }',
  '{ a: true, b: false, c: null, d: undefined }',
  '{ a: [1, 2, 3,], b: { c: { d: [] } }, }',
  '{ b: 1, "2": 2, "1": 3 }',
  '{ "a.b": 1, "$x": 2, "with space": 3, _ok$: 4, "ünï": 5 }',
  '{ id: ObjectId("65f1c0de9a1b2c3d4e5f6a7b") }',
  '{ id: ObjectId() }',
  '{ n: NumberLong(9), m: NumberLong("9223372036854775807"), i: NumberInt(5), d: NumberDecimal("1.50") }',
  '{ at: ISODate("2026-11-18T09:00:00Z"), d: new Date("2026-01-02"), n: new Date(0), now: new Date() }',
  '{ at: Date() }',
  '{ t: Timestamp(1, 2), t2: Timestamp({ t: 3, i: 4 }) }',
  '{ r: /ab+c/i, s: RegExp("x", "m") }',
  '{ u: UUID("0e2b3d4c-1a2b-4c3d-8e9f-0a1b2c3d4e5f"), b: BinData(0, "AQID"), h: HexData(0, "0a0b") }',
  '{ mn: MinKey(), mx: MaxKey() }',
  '{ d: Double(2), d2: 2.0, d3: -1.25e-7, big: 1e21, small: 1e-7 }',
  '{ a: "line\\nbreak\\ttab \\u00e9 \\"q\\"" }',
  '// a comment\n{ a: 1 /* inner */ }',
  '[ { $match: { status: "paid" } }, { $group: { _id: "$customer", total: { $sum: "$total" } } } ]',
  '{ $and: [ { a: { $gte: 10, $lte: 50 } }, { b: { $in: ["x", "y", "z"] } }, { c: { $exists: true } } ], d: { $regex: "^a" } }',
  '{ aVeryLongFieldName: "a very long value that goes on", anotherLongFieldName: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10], third: { nested: { deeper: "value" } } }',
  '{ a: ',
  '{ a: 1 ',
  '{ a: 1 } x',
  '{ a b }',
  '[ 1, 2',
  '{ "a": "unterminated }',
  '{ a: ObjectId("bad") }',
  '{ a: NumberInt("x") }',
  '{ a: Unknown(1) }',
  '{ a: 1, a: 2 }',
  '{\n  a: 1,\n  b: \n}',
  '{ é: 1 }',
  '',
  '   ',
  '"text"',
  '42',
  '-',
  '{ a: 0x }',
  '{ a: 1.2.3 }',
];

const layouts = {
  oneLine: { kind: 'one-line' },
  filter: { kind: 'filter' },
  pretty: { kind: 'pretty', width: 76 },
} as const;

const values = texts.map((text) => {
  const parsed = parsedValue(text, now, newId);
  return parsed.ok
    ? {
        text,
        parsed,
        oneLine: formattedValue(parsed.value, layouts.oneLine),
        filter: formattedValue(parsed.value, layouts.filter),
        pretty: formattedValue(parsed.value, layouts.pretty),
      }
    : { text, parsed };
});

const scanned = [
  '[ { $match: { st',
  '[ { $group: { _id: "$a", n: { $sum: 1 } } }, { $sort: { ',
  '{ a: "in a str',
  "{ a: 'single",
  '{ a: 1 } ',
  '{ a: [ 1, { b: ',
  '{ a: ObjectId(',
  '{ a: 1, // comment',
  '{ a: /* block',
  '{ a: /reg',
  '{ $lookup: { from: "',
  '{ a: { $in: [ "x", ',
  '{ "quoted key": ',
  '{ a: 1, b',
  '',
].flatMap((text) =>
  [0, Math.floor(text.length / 2), text.length].map((cursor) => ({ text, cursor, scan: scan(text, cursor) })),
);

const documents = [
  {
    _id: { $oid: '65f1c0de9a1b2c3d4e5f6a7b' },
    status: 'paid',
    total: { $numberDouble: '20.5' },
    items: [{ sku: 'A1', n: { $numberInt: '2' } }],
    at: { $date: { $numberLong: '1794992400000' } },
  },
  {
    _id: { $oid: '65f1c0de9a1b2c3d4e5f6a7c' },
    status: 'paid',
    total: { $numberInt: '7' },
    embedding: [{ $numberDouble: '0.1' }, { $numberDouble: '0.2' }, { $numberDouble: '0.3' }],
  },
  {
    _id: { $oid: '65f1c0de9a1b2c3d4e5f6a7d' },
    status: 'open',
    total: null,
    items: [],
    embedding: [{ $numberDouble: '0.5' }, { $numberInt: '1' }],
    tags: ['a', 'b'],
    quantity: { $numberLong: '9' },
  },
  { _id: 'text-id', status: 'open', nested: { a: { b: true } }, total: { $numberDecimal: '1.50' } },
];

writeFileSync(join(out, 'mongosh-values.json'), `${JSON.stringify(values, null, 2)}\n`);
writeFileSync(join(out, 'complete-scan.json'), `${JSON.stringify(scanned, null, 2)}\n`);
writeFileSync(
  join(out, 'complete-fields.json'),
  `${JSON.stringify({ documents, fields: fieldsOfDocuments(documents) }, null, 2)}\n`,
);
