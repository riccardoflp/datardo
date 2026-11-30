// The project's own checks, which no tool does: R1.1 the dependencies of D22, R2.1 a module for each built card and a
// card for each module, and the identifier in each Rust module of a card, R8.2 TODOs that name an open question, R10.11
// the controls of the window drawn by the kit only. Each returns the problems it found, as lines of text; scripts/check.mjs runs them, and test/unit/workshop/checks.test.ts
// tries them on folders made for the test.
import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { join, relative, sep } from 'node:path';

/** The dependencies decision D22 allows: names, or prefixes ending in `/` for families of packages. */
// D80: the drivers, `ssh2` and `json5` went with the TypeScript core; `mongodb` is a dev dependency of the tests.
export const allowedDependencies = [
  // D87: the parser and the generator of the playground's rewriting, in place of acorn.
  '@babel/parser',
  '@babel/generator',
  '@babel/types',
  'chart.js',
  'react',
  'react-dom',
  '@radix-ui/',
  '@codemirror/',
  '@lezer/',
  '@tanstack/react-virtual',
  '@vscode/codicons',
  // D66: the fonts of the interface and of code.
  '@fontsource-variable/inter',
  '@fontsource-variable/jetbrains-mono',
  // D75: the window's bridge to the Rust core on Tauri.
  '@tauri-apps/api',
];

function files(folder, extensions) {
  if (!existsSync(folder)) {
    return [];
  }
  return readdirSync(folder, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile() && extensions.some((extension) => entry.name.endsWith(extension)))
    .map((entry) => join(entry.parentPath, entry.name));
}

/** R1.1: the dependencies of the package.json in `root` that D22 does not list. */
export function checkDependencies(root) {
  const dependencies = Object.keys(JSON.parse(readFileSync(join(root, 'package.json'), 'utf8')).dependencies ?? {});
  const allowed = (name) =>
    allowedDependencies.some((entry) => (entry.endsWith('/') ? name.startsWith(entry) : name === entry));
  return dependencies.filter((name) => !allowed(name)).map((name) => `R1.1: ${name} is not a dependency of D22.`);
}

/** The status of every card, from the index of the catalog. */
export function cardStatuses(root) {
  const index = readFileSync(join(root, 'docs', 'features', 'README.md'), 'utf8');
  const statuses = new Map();
  const row = /^\| \[`([a-z0-9-]+\.[a-z0-9-]+)`\]\([^)]*\) \| [^|]*\| (\w+) \|[^|]*\| (\w+) \|$/gm;
  for (const match of index.matchAll(row)) {
    statuses.set(match[1], match[3]);
  }
  return statuses;
}

/** Modules of src/features that are not a card's: the commands, the texts and the types an area shares. */
const sharedModules = new Set(['commands.ts', 'text.ts', 'types.ts', 'index.ts']);

/** The cards whose module the Rust core has: core/features/src/<area>/<action>.rs, dashes as underscores. */
function rustCardModules(root) {
  const featureFolder = join(root, 'core', 'features', 'src');
  return new Set(
    files(featureFolder, ['.rs'])
      .map((file) => relative(featureFolder, file).split(sep))
      .filter((path) => path.length === 2)
      .map(
        ([area, name]) =>
          `${area.replaceAll('_', '-')}.${name.replace(/\.rs$/, '').replace(/_$/, '').replaceAll('_', '-')}`,
      ),
  );
}

/**
 * R2.1: a module of src/features/<area>/ that names no card, a built card's module that does not say its identifier,
 * and a built card with no module, in the window's TypeScript or in the Rust core. The runner's cards live in the
 * runner, as their cards say.
 */
export function checkFeatureModules(root) {
  const problems = [];
  const statuses = cardStatuses(root);
  const featureFolder = join(root, 'src', 'features');
  const modules = new Set();
  for (const file of files(featureFolder, ['.ts', '.tsx'])) {
    const path = relative(featureFolder, file).split(sep);
    if (path.length !== 2 || path[1].endsWith('.d.ts')) {
      continue;
    }
    const identifier = `${path[0]}.${path[1].replace(/\.tsx?$/, '')}`;
    // A shared module of an area (its commands, text, types, index) is also a card's module when a card has its name,
    // as palette.commands does.
    if (sharedModules.has(path[1]) && !statuses.has(identifier)) {
      continue;
    }
    modules.add(identifier);
    if (!statuses.has(identifier)) {
      problems.push(`R2.1: ${relative(root, file)} is the module of no card.`);
    } else if (!readFileSync(file, 'utf8').includes(`Feature: ${identifier}`)) {
      problems.push(`R2.1: ${relative(root, file)} does not say "Feature: ${identifier}" in a doc comment.`);
    }
  }
  const rust = rustCardModules(root);
  for (const [identifier, status] of statuses) {
    const built = status === 'Built' || status === 'Seen';
    if (built && !modules.has(identifier) && !rust.has(identifier) && !identifier.startsWith('runner.')) {
      problems.push(`R2.1: ${identifier} is built but src/features/${identifier.replace('.', '/')}.ts is missing.`);
    }
  }
  return problems;
}

/**
 * R2.1 for the Rust core: a module of core/features/src/<area>/ named after a card (dashes as underscores, a keyword
 * with a trailing underscore: `type_.rs`) says the card's identifier in its doc comment, `//! Feature: area.action`.
 */
export function checkRustFeatureModules(root) {
  const problems = [];
  const statuses = cardStatuses(root);
  const featureFolder = join(root, 'core', 'features', 'src');
  for (const file of files(featureFolder, ['.rs'])) {
    const path = relative(featureFolder, file).split(sep);
    if (path.length !== 2) {
      continue;
    }
    const name = path[1].replace(/\.rs$/, '').replace(/_$/, '');
    const identifier = `${path[0].replaceAll('_', '-')}.${name.replaceAll('_', '-')}`;
    if (
      statuses.has(identifier) &&
      !new RegExp(`Feature: ${identifier.replace('.', '\\.')}(?![a-z-])`).test(readFileSync(file, 'utf8'))
    ) {
      problems.push(`R2.1: ${relative(root, file)} does not say "Feature: ${identifier}" in a doc comment.`);
    }
  }
  return problems;
}

/** R8.2: a TODO in the sources, of the window and of the cores, that names no open question. */
export function checkTodos(root) {
  const problems = [];
  const sources = [...files(join(root, 'src'), ['.ts', '.tsx', '.css']), ...files(join(root, 'core'), ['.rs'])];
  for (const file of sources) {
    readFileSync(file, 'utf8')
      .split('\n')
      .forEach((line, number) => {
        if (/\bTODO\b/.test(line) && !/\bTODO\b.*\bQ\d+\b/.test(line)) {
          problems.push(`R8.2: ${relative(root, file)}:${number + 1}: a TODO names an open question (Qn).`);
        }
      });
  }
  return problems;
}

/** What draws a control of the browser's own, in a component (`.tsx`) and in a style (`.css`). */
const ownControls = [
  { extension: '.tsx', pattern: /<select\b/u, what: 'renders a <select>' },
  { extension: '.tsx', pattern: /\btype=(?:"|'|\{'|\{")checkbox\b/u, what: 'renders an <input type="checkbox">' },
  { extension: '.tsx', pattern: /\btype=(?:"|'|\{'|\{")radio\b/u, what: 'renders an <input type="radio">' },
  { extension: '.css', pattern: /(?:^|[\s;{])(?:-webkit-|-moz-)?appearance\s*:/u, what: 'sets appearance' },
];

/**
 * R10.11: a file of src/ui outside src/ui/components that renders a select, a checkbox or a radio of the browser's
 * own, or sets `appearance`: the kit draws every control (D88).
 */
export function checkOwnControls(root) {
  const problems = [];
  const window = join(root, 'src', 'ui');
  const kit = join(window, 'components');
  for (const file of files(window, ['.tsx', '.css'])) {
    if (file.startsWith(kit + sep)) {
      continue;
    }
    readFileSync(file, 'utf8')
      .split('\n')
      .forEach((line, number) => {
        for (const control of ownControls) {
          if (file.endsWith(control.extension) && control.pattern.test(line)) {
            problems.push(`R10.11: ${relative(root, file)}:${number + 1} ${control.what}; draw it with the kit.`);
          }
        }
      });
  }
  return problems;
}

/** Every problem of the project's own checks, for the repository in `root`. */
export function ownProblems(root) {
  return [
    ...checkDependencies(root),
    ...checkFeatureModules(root),
    ...checkRustFeatureModules(root),
    ...checkTodos(root),
    ...checkOwnControls(root),
  ];
}
