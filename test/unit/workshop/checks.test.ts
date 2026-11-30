import { execFileSync } from 'node:child_process';
import { mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';
import { crateLayerProblems } from '../../../scripts/crate-layers.mjs';
import {
  checkDependencies,
  checkFeatureModules,
  checkOwnControls,
  checkRustFeatureModules,
  checkTodos,
} from '../../../scripts/own-checks.mjs';

const root = join(import.meta.dirname, '..', '..', '..');
const folders: string[] = [];

async function repository(files: Record<string, string>): Promise<string> {
  const folder = await mkdtemp(join(tmpdir(), 'datardo-check-'));
  folders.push(folder);
  for (const [path, text] of Object.entries(files)) {
    await mkdir(dirname(join(folder, path)), { recursive: true });
    await writeFile(join(folder, path), text, 'utf8');
  }
  return folder;
}

const index = [
  '| Feature | Title | Kind | Milestone | Status |',
  '| --- | --- | --- | --- | --- |',
  '| [`window.zoom`](window.md#x) | Zoom | Operation | M1 | Built |',
  '| [`window.theme`](window.md#y) | Theme | Operation | M1 | Specified |',
].join('\n');

afterEach(async () => {
  await Promise.all(folders.splice(0).map((folder) => rm(folder, { recursive: true, force: true })));
});

describe('the checks of the workshop', () => {
  it('fail on a dependency that D22 does not list', async () => {
    const folder = await repository({
      'package.json': JSON.stringify({ dependencies: { react: '1', lodash: '4', '@codemirror/view': '6' } }),
    });
    expect(checkDependencies(folder)).toEqual(['R1.1: lodash is not a dependency of D22.']);
  });

  it('fail on a built card without its module, and on a module of no card', async () => {
    const folder = await repository({
      'docs/features/README.md': index,
      'src/features/window/theme.ts': '/** Feature: window.theme */\n',
      'src/features/window/stray.ts': '/** Feature: window.stray */\n',
    });
    expect(checkFeatureModules(folder)).toEqual([
      `R2.1: ${join('src', 'features', 'window', 'stray.ts')} is the module of no card.`,
      'R2.1: window.zoom is built but src/features/window/zoom.ts is missing.',
    ]);
  });

  it('take the Rust module of a built card for its module', async () => {
    const folder = await repository({
      'docs/features/README.md': index,
      'core/features/src/window/zoom.rs': '//! Feature: window.zoom\n',
    });
    expect(checkFeatureModules(folder)).toEqual([]);
  });

  it('fail on a Rust module of a card that does not say its identifier', async () => {
    const folder = await repository({
      'docs/features/README.md': index,
      'core/features/src/window/zoom.rs': '//! Feature: window.zoom-in, which is another card.\n',
      'core/features/src/window/theme.rs': '//! Feature: window.theme. The theme.\n',
      'core/features/src/window/text.rs': '//! The texts of the area.\n',
    });
    expect(checkRustFeatureModules(folder)).toEqual([
      `R2.1: ${join('core', 'features', 'src', 'window', 'zoom.rs')} does not say "Feature: window.zoom" in a doc comment.`,
    ]);
  });

  it('fail on a TODO that names no open question', async () => {
    const folder = await repository({
      'src/main/a.ts': '// TODO Q19: one tab per collection\n// TODO later\n',
    });
    expect(checkTodos(folder)).toEqual([`R8.2: ${join('src', 'main', 'a.ts')}:2: a TODO names an open question (Qn).`]);
  });

  it('fail on a TODO of the Rust core that names no open question', async () => {
    const folder = await repository({ 'core/app/src/a.rs': '// TODO later\n// TODO Q151: the frame\n' });
    expect(checkTodos(folder)).toEqual([
      `R8.2: ${join('core', 'app', 'src', 'a.rs')}:1: a TODO names an open question (Qn).`,
    ]);
  });

  it('fail on a control of the browser outside the kit (R10.11)', async () => {
    const folder = await repository({
      'src/ui/pages/a.tsx': '<select value={x}>\n<input type="checkbox" />\n<input type="text" />\n',
      'src/ui/pages/a.module.css': '.x {\n  appearance: none;\n}\n',
      'src/ui/components/checkbox.tsx': '<input type="checkbox" />\n<select>\n',
      'src/ui/components/checkbox.module.css': '.x {\n  appearance: none;\n}\n',
    });
    const page = join('src', 'ui', 'pages', 'a.tsx');
    expect(checkOwnControls(folder).sort()).toEqual([
      `R10.11: ${join('src', 'ui', 'pages', 'a.module.css')}:2 sets appearance; draw it with the kit.`,
      `R10.11: ${page}:1 renders a <select>; draw it with the kit.`,
      `R10.11: ${page}:2 renders an <input type="checkbox">; draw it with the kit.`,
    ]);
  });

  it('fail on a crate of the core that uses what its layer may not', async () => {
    const folder = await repository({
      'core/features/Cargo.toml': '[package]\nname = "datardo-features"\n',
      'core/shared/Cargo.toml': '[package]\nname = "datardo-shared"\n\n[lints]\nworkspace = true\n',
    });
    const member = (name: string, manifest: string, dependencies: string[]) => ({
      id: `${name} 0.1.0`,
      name,
      manifest_path: join(folder, manifest),
      dependencies: dependencies.map((dependency) => ({ name: dependency, kind: null })),
    });
    const crate = (name: string) => ({ id: `${name} 1.0.0`, name, manifest_path: '', dependencies: [] });
    const metadata = {
      workspace_members: ['datardo-features 0.1.0', 'datardo-shared 0.1.0'],
      packages: [
        member('datardo-features', 'core/features/Cargo.toml', ['datardo-shared', 'datardo-engines', 'mongodb']),
        member('datardo-shared', 'core/shared/Cargo.toml', ['serde', 'left-pad']),
        crate('serde'),
        crate('left-pad'),
        crate('tokio'),
      ],
      resolve: {
        nodes: [
          { id: 'datardo-shared 0.1.0', deps: [{ pkg: 'serde 1.0.0', dep_kinds: [{ kind: null }] }] },
          { id: 'serde 1.0.0', deps: [{ pkg: 'tokio 1.0.0', dep_kinds: [{ kind: null }] }] },
        ],
      },
    };
    expect(crateLayerProblems(metadata)).toEqual([
      'R1.3: datardo-features may not use datardo-engines.',
      'R1.4: datardo-features uses mongodb, which only datardo-engines may use.',
      "R12.1: datardo-features does not take the workspace's lints ([lints] workspace = true).",
      'R1.1: datardo-shared uses left-pad, which D79 does not list.',
      'R1.5: datardo-shared is pure, and links tokio.',
    ]);
  });

  it('fail on an import from src/features to src/engines', async () => {
    const folder = await repository({
      'src/engines/mongodb/connect.ts': 'export const connect = 1;\n',
      'src/features/document/delete.ts':
        "import { connect } from '../../engines/mongodb/connect';\nexport const x = connect;\n",
      'tsconfig.json': JSON.stringify({ compilerOptions: { module: 'ESNext', moduleResolution: 'Bundler' } }),
    });
    const report = (): string => {
      try {
        return execFileSync(
          process.execPath,
          [
            join(root, 'node_modules', 'dependency-cruiser', 'bin', 'dependency-cruiser.mjs'),
            'src',
            '--config',
            join(root, '.dependency-cruiser.cjs'),
          ],
          { cwd: folder, encoding: 'utf8', stdio: 'pipe' },
        );
      } catch (error: unknown) {
        return `failed: ${String((error as { stdout?: unknown }).stdout)}`;
      }
    };
    expect(report()).toMatch(/^failed: [\s\S]*features-use-shared-only/);
  }, 30_000);
});
