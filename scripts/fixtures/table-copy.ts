// Writes the JSON fixture of the Rust tests of the copy formats, the rows and the colors of the table:
// node scripts/run-ts.mjs "$PWD" scripts/fixtures/table-copy.ts core/features/tests/fixtures/table
// npx prettier --write core/features/tests/fixtures/table
/**
 * What `copyText` writes in each format, what `rowsOfDocuments` lays out and what `tableFormat` colors, for pages of
 * every BSON type, of the three people and of texts and numbers CSV and JSON write apart, so that the Rust port gives
 * the same texts and the same JSON.
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { BSON } from 'mongodb';
import { copyFormats, copyText } from '../../src/features/table/copy-text';
import { columnsOfDocuments } from '../../src/features/table/detect-columns';
import { tableFormat, type TableFormat } from '../../src/features/table/format-table';
import { rowsOfDocuments } from '../../src/features/table/rows';
import type { FormatRule } from '../../src/shared/formatting-rules';
import type { Document } from '../../src/features/table/types';
import { canonical, everyType } from '../../test/unit/query/values';
import { documentOf, people } from '../../test/unit/table/people';

const out = process.argv[process.argv.length - 1] ?? '.';

const odd: Document[] = [
  documentOf({
    _id: 1,
    ' lead': ' space',
    trail: 'space ',
    quote: 'say "hi"',
    lines: 'a\r\nb',
    comma: 'a,b',
    tab: '\tx',
    big: 1e21,
    small: 1.5e-7,
    negativeZero: new BSON.Double(-0),
    10: 'ten',
    2: 'two',
    nested: [[1, 2], { a: [3] }],
    unicode: 'é😀',
  }),
  documentOf({
    _id: 2,
    nested: [],
    when: new Date(-62198755200000),
    id: new BSON.ObjectId('65f1c0de65f1c0de65f1c0de'),
  }),
  {
    _id: canonical(new BSON.Int32(3)),
    far: { $date: { $numberLong: '9000000000000000000' } },
    undef: { $undefined: true },
  },
];

const pages: readonly {
  readonly name: string;
  readonly documents: readonly Document[];
  readonly expanded: string[];
}[] = [
  { name: 'everyType', documents: [everyType], expanded: ['document', 'array'] },
  { name: 'people', documents: people, expanded: ['items', 'address', 'items.options'] },
  { name: 'onePerson', documents: people.slice(0, 1), expanded: [] },
  { name: 'odd', documents: odd, expanded: ['nested'] },
  { name: 'none', documents: [], expanded: [] },
];

const copies = pages.map(({ name, documents, expanded }) => {
  const columns = columnsOfDocuments(documents, expanded);
  return {
    name,
    documents,
    columns,
    texts: Object.fromEntries(
      copyFormats.map((format) => [format, copyText(documents, format, 'my "orders"', columns)]),
    ),
  };
});

const rules: FormatRule[] = [
  { id: 'r1', condition: '{ name: "Bob" }', color: 'red' },
  { id: 'r2', condition: '{ "items.qty": { $gt: 1 } }', color: 'green', field: 'items.qty' },
  { id: 'r3', kind: 'field', field: 'items.sku', target: 'cell', mode: 'auto' },
  { id: 'r4', kind: 'field', field: 'address.city', target: 'row', mode: 'auto', name: 'By city' },
  { id: 'r5', kind: 'field', field: '_id', target: 'cell', mode: 'scale', scale: { from: 'red', to: 'green' } },
  { id: 'r6', condition: '{ tags: "a" }', color: 'blue', field: 'tags' },
  { id: 'r7', condition: '{ email: { $exists: true } }', color: 'teal', field: 'email', enabled: false },
  { id: 'r8', condition: '{ $where: "1" }', color: 'red' },
];

function plainFormat(format: TableFormat): unknown {
  return {
    documents: format.documents.map((document) => ({
      ...(document.row === undefined ? {} : { row: document.row }),
      cells: Object.fromEntries(document.cells),
      elements: Object.fromEntries(
        [...document.elements].map(([key, colors]) => [key, colors.map((each) => each ?? null)]),
      ),
    })),
    problems: format.problems,
  };
}

const formatted = tableFormat(rules, people, false, 0);
const columns = columnsOfDocuments(people, ['items', 'address', 'items.options']);
const rows = {
  rules,
  expanded: ['items', 'address', 'items.options'],
  format: plainFormat(formatted),
  rows: rowsOfDocuments(people, columns, 41, { format: formatted, rules }),
};

mkdirSync(out, { recursive: true });
writeFileSync(`${out}/copy.json`, `${JSON.stringify({ copies, rows }, null, 2)}\n`);
