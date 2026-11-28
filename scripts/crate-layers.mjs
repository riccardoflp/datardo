// The layers of the Rust core, as `cargo metadata` gives them: R1.1 the crates of D79, R1.3 which crate of the core
// may use which, R1.4 the crates only one layer may use, R1.5 the pure crates, and R12.1 the workspace's lints in
// every crate. scripts/check-rust.mjs runs it; `node scripts/crate-layers.mjs` runs it alone.
import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';

/** The crates D79 allows, and those added to it since: names, or prefixes ending in `-` for families. */
export const allowedCrates = [
  'tauri',
  'tauri-build',
  'tauri-plugin-',
  'tokio',
  'tokio-util',
  'futures-util',
  'serde',
  'serde_json',
  'mongodb',
  'bson',
  'rustls',
  'tokio-rustls',
  'rustls-native-certs',
  'russh',
  'keyring',
  'keyring-core',
  'ts-rs',
  'rmcp',
  'rquickjs',
  'regress',
  'flate2',
  'aes',
  'aes-gcm',
  'cbc',
  'pbkdf2',
  'sha1',
  'sha2',
  'getrandom',
  'zeroize',
  'windows-dpapi',
  'tempfile',
  'pkcs8',
  // D83: the check for a newer version.
  'reqwest',
  // In Cargo.toml since the start of the port, for the bytes of the bridge and of the stored files; D79 does not
  // name it.
  'base64',
];

/** The crates of the core and the crates of the core each may use (architecture.md, "Who may use whom"). */
export const layers = {
  'datardo-shared': [],
  'datardo-features': ['datardo-shared'],
  'datardo-engines': ['datardo-shared'],
  'datardo-storage': ['datardo-shared'],
  'datardo-runner': ['datardo-shared', 'datardo-features'],
  'datardo-playground': [],
  datardo: [
    'datardo-shared',
    'datardo-features',
    'datardo-engines',
    'datardo-storage',
    'datardo-runner',
    'datardo-playground',
  ],
};

/** The crates only one crate of the core may use (R1.4): names, or prefixes ending in `-`. */
export const ownedCrates = {
  datardo: ['tauri', 'tauri-build', 'tauri-plugin-'],
  'datardo-engines': ['mongodb', 'bson', 'russh', 'rustls', 'tokio-rustls', 'rustls-native-certs', 'pkcs8', 'reqwest'],
  'datardo-storage': ['keyring', 'keyring-core', 'windows-dpapi', 'aes', 'aes-gcm', 'cbc', 'pbkdf2'],
  'datardo-playground': ['rquickjs'],
};

/** The crates whose code may use nothing that reaches outside the process: no runtime, file, clock or network. */
export const pureCrates = ['datardo-shared', 'datardo-features'];

/** What a pure crate may not link, even through another crate (R1.5). */
const effectCrates = [
  'tokio',
  'tokio-',
  'mio',
  'socket2',
  'futures-util',
  'tauri',
  'tauri-',
  'wry',
  'tao',
  'mongodb',
  'bson',
  'russh',
  'rustls',
  'rustls-',
  'ring',
  'keyring',
  'keyring-',
  'rquickjs',
  'tempfile',
  'getrandom',
  'rand',
  'reqwest',
  'hyper',
];

function matches(name, entries) {
  return entries.some((entry) => (entry.endsWith('-') ? name.startsWith(entry) : name === entry));
}

/** The dependencies that run in the product: normal and build, not those of the tests. */
function linked(dependency) {
  return dependency.kind !== 'dev';
}

/** `cargo metadata` of the workspace in `root`. */
export function readMetadata(root) {
  const result = spawnSync('cargo', ['metadata', '--format-version', '1', '--locked'], {
    cwd: root,
    encoding: 'utf8',
    maxBuffer: 256 * 1024 * 1024,
  });
  if (result.status !== 0) {
    throw new Error(`cargo metadata failed: ${result.stderr}`);
  }
  return JSON.parse(result.stdout);
}

/** Every crate a crate links, through the others: the closure of its normal and build dependencies. */
function linkedClosure(metadata, id) {
  const nodes = new Map(metadata.resolve.nodes.map((node) => [node.id, node]));
  const seen = new Set();
  const stack = [id];
  while (stack.length > 0) {
    const node = nodes.get(stack.pop());
    for (const dependency of node?.deps ?? []) {
      const runs = dependency.dep_kinds.some((kind) => kind.kind !== 'dev');
      if (runs && !seen.has(dependency.pkg)) {
        seen.add(dependency.pkg);
        stack.push(dependency.pkg);
      }
    }
  }
  const names = new Map(metadata.packages.map((item) => [item.id, item.name]));
  return [...seen].map((dependency) => names.get(dependency));
}

/** R1.1, R1.3, R1.4: the problems of one dependency of a crate of the core. */
function dependencyProblems(member, name) {
  if (name in layers) {
    return layers[member].includes(name) ? [] : [`R1.3: ${member} may not use ${name}.`];
  }
  const problems = matches(name, allowedCrates) ? [] : [`R1.1: ${member} uses ${name}, which D79 does not list.`];
  for (const [owner, owned] of Object.entries(ownedCrates)) {
    if (owner !== member && matches(name, owned)) {
      problems.push(`R1.4: ${member} uses ${name}, which only ${owner} may use.`);
    }
  }
  return problems;
}

/** R1.5: what a pure crate links that reaches outside the process. */
function purityProblems(metadata, member) {
  if (!pureCrates.includes(member.name)) {
    return [];
  }
  return linkedClosure(metadata, member.id)
    .filter((name) => matches(name, effectCrates))
    .map((name) => `R1.5: ${member.name} is pure, and links ${name}.`);
}

/** R12.1: a crate that does not take the workspace's lints. */
function lintProblems(member) {
  const manifest = readFileSync(member.manifest_path, 'utf8');
  return /^\[lints\]\s*\nworkspace = true\s*$/m.test(manifest)
    ? []
    : [`R12.1: ${member.name} does not take the workspace's lints ([lints] workspace = true).`];
}

/** The problems of the crates' layers, as lines of text. */
export function crateLayerProblems(metadata) {
  const problems = [];
  const members = metadata.packages.filter((item) => metadata.workspace_members.includes(item.id));
  for (const member of members) {
    if (layers[member.name] === undefined) {
      problems.push(`R1.3: ${member.name} is not a crate of architecture.md; add it to scripts/crate-layers.mjs.`);
      continue;
    }
    for (const dependency of member.dependencies.filter(linked)) {
      problems.push(...dependencyProblems(member.name, dependency.name));
    }
    problems.push(...purityProblems(metadata, member), ...lintProblems(member));
  }
  return problems;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) {
  const root = join(import.meta.dirname, '..');
  const problems = crateLayerProblems(readMetadata(root));
  for (const problem of problems) {
    process.stderr.write(`${problem}\n`);
  }
  process.stdout.write(problems.length === 0 ? 'no problems\n' : `${problems.length} problems\n`);
  process.exit(problems.length === 0 ? 0 : 1);
}
