// Writes core/playground/runtime/runtime.js: the runtime of the playground (src/main/playground/script.ts and what it
// uses) bundled into one ES2020 script for QuickJS (D78, Q150), with node:vm, node:crypto and the timer of `sleep`
// given by the process of the run (core/playground/js). The file is committed, so that building the Rust core needs
// no Node; run this again after changing the runtime: `node scripts/build-playground-runtime.mjs`.
//
// It also writes again core/playground/tests/rewritten.json, the scripts the Rust tests run, each with its text as
// playground.rewrite gives it (src/features/playground/rewrite.ts): a test adds its script with "" and runs this.
//
// `--check` writes nothing and fails when a committed file is not what the sources give.
import { readFileSync, writeFileSync } from 'node:fs';
import { join, relative } from 'node:path';
import { build } from 'rolldown';

const root = join(import.meta.dirname, '..');
const shims = join(root, 'core', 'playground', 'js');
const runtimeFile = join(root, 'core', 'playground', 'runtime', 'runtime.js');
const fixturesFile = join(root, 'core', 'playground', 'tests', 'rewritten.json');
const check = process.argv.includes('--check');

const banner = [
  "// The runtime of Datardo's playground for QuickJS, written by scripts/build-playground-runtime.mjs from",
  '// src/main/playground and core/playground/js. Do not edit: change the sources and run the script again.',
].join('\n');

function fail(message) {
  process.stderr.write(`${message}\n`);
  process.exit(1);
}

/** The one chunk of a build. */
function onlyChunk(result) {
  const [chunk, ...others] = result.output;
  if (chunk === undefined || chunk.type !== 'chunk' || others.length > 0) {
    fail('The build did not give one file.');
  }
  return chunk.code.endsWith('\n') ? chunk.code : `${chunk.code}\n`;
}

async function runtimeScript() {
  const code = onlyChunk(
    await build({
      input: join(shims, 'entry.ts'),
      platform: 'neutral',
      cwd: root,
      resolve: {
        alias: {
          'node:vm': join(shims, 'vm.ts'),
          'node:crypto': join(shims, 'crypto.ts'),
        },
      },
      transform: {
        target: 'es2020',
        inject: { setTimeout: [join(shims, 'timers.ts'), 'setTimeout'] },
      },
      // The runtime takes only a name from the rewriting (src/shared/playground/rewrite.ts), which the core runs
      // before the process starts: acorn, which it parses with, is left out.
      treeshake: { moduleSideEffects: (id) => !id.includes('acorn') },
      write: false,
      output: { format: 'iife', banner, comments: false, minify: false },
    }),
  );
  for (const node of ['require(', 'node:', 'process.']) {
    if (code.includes(node)) {
      fail(`The runtime bundle still uses ${node}: it must run without Node.`);
    }
  }
  return code;
}

async function rewrittenScripts() {
  const rewriter = onlyChunk(
    await build({
      input: join(root, 'src', 'features', 'playground', 'rewrite.ts'),
      platform: 'node',
      cwd: root,
      write: false,
      output: { format: 'esm' },
    }),
  );
  const { rewritten } = await import(`data:text/javascript;base64,${Buffer.from(rewriter).toString('base64')}`);
  const sources = Object.keys(JSON.parse(readFileSync(fixturesFile, 'utf8')));
  const fixtures = {};
  for (const source of sources) {
    const result = rewritten(source);
    if (result.kind !== 'rewritten') {
      fail(`${JSON.stringify(source)} does not parse: ${result.message}`);
    }
    fixtures[source] = result.code;
  }
  return `${JSON.stringify(fixtures, null, 2)}\n`;
}

function read(file) {
  try {
    return readFileSync(file, 'utf8');
  } catch {
    return '';
  }
}

const outputs = [
  [runtimeFile, await runtimeScript()],
  [fixturesFile, await rewrittenScripts()],
];
for (const [file, text] of outputs) {
  const name = relative(root, file).replaceAll('\\', '/');
  if (check) {
    if (read(file) !== text) {
      fail(`${name} is not what the sources give: run node scripts/build-playground-runtime.mjs`);
    }
    process.stdout.write(`${name} is up to date\n`);
  } else {
    writeFileSync(file, text, 'utf8');
    process.stdout.write(`wrote ${name} (${text.length} bytes)\n`);
  }
}
