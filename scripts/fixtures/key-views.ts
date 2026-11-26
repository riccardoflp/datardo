// Writes the JSON of views of the keys area for states the Rust port compares with:
// node scripts/run-ts.mjs "$PWD" scripts/fixtures/key-views.ts <out.json>
import { writeFileSync } from 'node:fs';
import { view as inspectView } from '../../src/features/key/inspect';
import { startingScan, view } from '../../src/features/key/show';
import { pattern } from '../../src/features/key/pattern';
import type { ConnectionId } from '../../src/shared/ids';

const name = (text: string): Uint8Array => new TextEncoder().encode(text);
const hex = (text: string): string => Array.from(name(text), (b) => b.toString(16).padStart(2, '0')).join('');
const replacer = (_key: string, value: unknown): unknown =>
  value instanceof Uint8Array ? { __datardo_bytes: Buffer.from(value).toString('base64') } : value;

const rows = ['b', 'a', 'gone:1', 'c'].map((each, index) => ({
  name: name(each),
  ...(index === 3 ? {} : { type: index === 1 ? 'hash' : 'string' }),
  ...(each === 'gone:1' ? { gone: true } : {}),
}));
const scan = { rows, cursor: '7', total: 40, calls: 3, run: { calls: 1, found: 4 }, ended: 'stopped' as const };
const state = {
  connection: { id: 'c-cache' as ConnectionId, name: 'Cache local', readOnly: false, connected: true },
  database: 2,
  field: 'ord',
  last: { typed: 'ord', pattern: pattern({ kind: 'typed', text: 'ord' }), type: 'hash' as const },
  scan,
  details: new Map([
    [hex('a'), { expiresAt: 1_763_400_090_000, size: 2048 }],
    [hex('b'), { expiresAt: null, size: 12, stale: true }],
    [hex('c'), { expiresAt: null, gone: true }],
  ]),
  sizesRefused: false,
  sort: { column: 'size' as const, direction: 'descending' as const },
  selection: { keys: new Set([hex('a'), hex('gone:1')]) },
  now: 1_763_400_000_000,
};
const { scan: _scan, ...unscanned } = state;
const readOnly = {
  ...unscanned,
  connection: { ...state.connection, readOnly: true },
  last: startingScan(undefined),
  sort: undefined,
  sizesRefused: true,
  previous: { scan: { ...scan, rows: [] }, last: startingScan(undefined) },
};
const inspect = inspectView({
  name: name('user:7'),
  readOnly: false,
  read: { kind: 'loaded', key: { type: 'list', timeLeft: 5000, size: 'refused', encoding: 'quicklist' }, readAt: 0 },
  now: 1000,
});
const out = process.argv[process.argv.length - 1] ?? 'key-views.json';
writeFileSync(out, JSON.stringify({ show: view(state), readOnly: view(readOnly), inspect }, replacer, 1));
