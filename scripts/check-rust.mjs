// npm run check:rust: every check of code-rules.md that a command can run on the Rust core, in the order of its
// table. `npm run check` runs it after the checks of the TypeScript. Stops at the first check that fails and says
// which. Cargo builds where CARGO_TARGET_DIR says, `target/` otherwise.
import { spawnSync } from 'node:child_process';
import { join } from 'node:path';
import { crateLayerProblems, readMetadata } from './crate-layers.mjs';

const root = join(import.meta.dirname, '..');

function fail(title) {
  process.stderr.write(`\nThe check "${title}" failed.\n`);
  process.exit(1);
}

function run(title, command, args) {
  process.stdout.write(`\n== ${title}\n`);
  const result = spawnSync(command, args, { cwd: root, stdio: 'inherit' });
  if (result.error !== undefined) {
    process.stderr.write(`${command}: ${result.error.message}\n`);
  }
  if (result.status !== 0) {
    fail(title);
  }
}

function crateLayers() {
  process.stdout.write('\n== crate layers\n');
  const problems = crateLayerProblems(readMetadata(root));
  for (const problem of problems) {
    process.stderr.write(`${problem}\n`);
  }
  if (problems.length > 0) {
    fail('crate layers');
  }
  process.stdout.write('no problems\n');
}

function cargoDeny() {
  const found = spawnSync('cargo', ['deny', '--version'], { cwd: root, encoding: 'utf8' });
  if (found.status !== 0) {
    process.stderr.write('cargo deny is not installed: cargo install cargo-deny --locked\n');
    fail('crate licenses');
  }
  run('crate licenses', 'cargo', ['deny', '--log-level', 'error', 'check', 'licenses']);
}

run('rustfmt', 'cargo', ['fmt', '--all', '--check']);
crateLayers();
cargoDeny();
run('clippy', 'cargo', ['clippy', '--workspace', '--all-targets', '--locked', '--', '-D', 'warnings']);
// The test bridge the UI tests start (D82), which the installers never build.
run('clippy of the test bridge', 'cargo', [
  'clippy',
  '-p',
  'datardo',
  '--all-targets',
  '--locked',
  '--features',
  'test-bridge',
  '--',
  '-D',
  'warnings',
]);
run('unit tests of the crates', 'cargo', ['test', '--workspace', '--lib', '--bins', '--locked']);
run('unit tests of the test bridge', 'cargo', [
  'test',
  '-p',
  'datardo',
  '--lib',
  '--locked',
  '--features',
  'test-bridge',
  'test_bridge::',
]);
run('tests of the shared types', 'cargo', ['test', '-p', 'datardo-shared', '--tests', '--locked']);
process.stdout.write('\nEvery check of the Rust core passed.\n');
