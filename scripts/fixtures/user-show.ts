// Writes the JSON fixture of the Rust test of user.show: node scripts/run-ts.mjs "$PWD" scripts/fixtures/user-show.ts core/features/tests/fixtures/user
// then: npx prettier --write core/features/tests/fixtures/user/show.json
/**
 * What `user.show` plans, as the TypeScript gives it, so that `core/features/src/user/show.rs` gives the same JSON
 * (`show.json`).
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import * as show from '../../src/features/user/show';
import { contextOn, local } from '../../test/unit/user/context';

const folder = process.argv[process.argv.length - 1] ?? '.';

const out = {
  plan: show.plan(contextOn('user.show'), { args: { connection: local.id, database: 'shop' } }),
};

mkdirSync(folder, { recursive: true });
writeFileSync(join(folder, 'show.json'), `${JSON.stringify(out, null, 1)}\n`, 'utf8');
