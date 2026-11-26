/**
 * Builds what the UI tests start, once per run (D82): the window with Vite (`out/window`), and the core with the
 * Cargo feature `test-bridge`, in `CARGO_TARGET_DIR` when it is set. The path of the core's program is given to the
 * workers as `DATARDO_TEST_BINARY`. `DATARDO_UI_NO_BUILD=1` builds nothing, for a run on what was built before.
 */
import { execFileSync } from 'node:child_process';
import { join } from 'node:path';

const root = join(import.meta.dirname, '..', '..');

function run(command: string, args: readonly string[]): void {
  execFileSync(command, args, { cwd: root, stdio: 'inherit', shell: process.platform === 'win32' });
}

export default function globalSetup(): void {
  const target = process.env['CARGO_TARGET_DIR'] ?? join(root, 'target');
  const program = join(target, 'debug', process.platform === 'win32' ? 'datardo.exe' : 'datardo');
  if (process.env['DATARDO_UI_NO_BUILD'] !== '1') {
    run('npm', ['run', 'window:build']);
    run('cargo', ['build', '-p', 'datardo', '--features', 'test-bridge']);
  }
  process.env['DATARDO_TEST_BINARY'] = program;
}
