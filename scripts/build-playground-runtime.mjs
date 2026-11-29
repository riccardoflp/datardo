// Writes core/playground/runtime/runtime.js: the runtime of the playground (src/main/playground/script.ts and what it
// uses) bundled into one ES2020 script for QuickJS (D78, Q150), with node:vm, node:crypto and the timer of `sleep`
// given by the process of the run (core/playground/js), and the rewriting and the statements of a script
// (src/shared/playground, with Babel's parser and generator, D87), which the process does since the Rust core parses
// no JavaScript. The file is committed, so that building the Rust core needs no Node; run this again after changing
// the runtime: `node scripts/build-playground-runtime.mjs`.
//
// `--check` writes nothing and fails when the committed file is not what the sources give.
import { readFileSync, writeFileSync } from 'node:fs';
import { join, relative } from 'node:path';
import { build } from 'rolldown';

const root = join(import.meta.dirname, '..');
const shims = join(root, 'core', 'playground', 'js');
const runtimeFile = join(root, 'core', 'playground', 'runtime', 'runtime.js');
const check = process.argv.includes('--check');

const banner = [
  "// The runtime of Datardo's playground for QuickJS, written by scripts/build-playground-runtime.mjs from",
  '// src/main/playground, src/shared/playground and core/playground/js. Do not edit: change the sources and run the',
  '// script again.',
].join('\n');

/**
 * What only Node has, as the bundle would use it: a call of `require` (not the `__require` of a module wrapped by the
 * bundler, nor the text `"require("` that Babel's generator writes), a module `node:…` named in quotes, and `process`.
 */
const nodeOnly = [
  ['require(', /(?<![\w$"'])require\(/u],
  ['node:', /["'`]node:/u],
  ['process.', /(?<![\w$.])process\./u],
];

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
        // A worktree whose node_modules is a link to another checkout's names the same modules: the comments of the
        // bundle say node_modules/…, never the path the link leads to.
        symlinks: false,
        // Babel's packages are CommonJS, with `main` and no `exports`, which a neutral platform does not read alone.
        mainFields: ['module', 'main'],
        alias: {
          'node:vm': join(shims, 'vm.ts'),
          'node:crypto': join(shims, 'crypto.ts'),
        },
      },
      transform: {
        target: 'es2020',
        inject: { setTimeout: [join(shims, 'timers.ts'), 'setTimeout'] },
        // @babel/types reads this variable of Node's to choose the checks of Babel 8; it is Babel 7's here.
        define: { 'process.env.BABEL_TYPES_8_BREAKING': 'false' },
      },
      write: false,
      output: { format: 'iife', banner, comments: false, minify: false },
    }),
  );
  for (const [name, pattern] of nodeOnly) {
    if (pattern.test(code)) {
      fail(`The runtime bundle still uses ${name}: it must run without Node.`);
    }
  }
  return code;
}

function read(file) {
  try {
    return readFileSync(file, 'utf8');
  } catch {
    return '';
  }
}

const text = await runtimeScript();
const name = relative(root, runtimeFile).replaceAll('\\', '/');
if (check) {
  if (read(runtimeFile) !== text) {
    fail(`${name} is not what the sources give: run node scripts/build-playground-runtime.mjs`);
  }
  process.stdout.write(`${name} is up to date\n`);
} else {
  writeFileSync(runtimeFile, text, 'utf8');
  process.stdout.write(`wrote ${name} (${text.length} bytes)\n`);
}
