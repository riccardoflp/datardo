// Writes resources/notices.txt: the license of every package and crate built into the application (R1.2), shipped
// with the installer (`bundle.resources` of core/app/tauri.conf.json, written before each `tauri build`).
//
// The packages are those of the window (`npm` `dependencies`); the crates those the application's crates use, through
// normal dependencies on any system (not those of the build or of the tests), from `cargo metadata`. A text met
// already, as most copies of the Apache-2.0 license are, is not written again: the crate names the one it is.
import { spawnSync } from 'node:child_process';
import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';

const root = join(import.meta.dirname, '..');

function run(command, args) {
  const result = spawnSync(command, args, {
    cwd: root,
    encoding: 'utf8',
    shell: process.platform === 'win32',
    maxBuffer: 256 * 1024 * 1024,
  });
  if (result.status !== 0) {
    process.stderr.write(result.stderr);
    process.exit(1);
  }
  return JSON.parse(result.stdout);
}

/** The packages of the window: name, license and the text of its license file. */
function packages() {
  const found = run('npx', ['license-checker-rseidelsohn', '--production', '--excludePrivatePackages', '--json']);
  return Object.keys(found)
    .sort()
    .map((name) => {
      const entry = found[name];
      const file =
        entry.licenseFile !== undefined && !/readme/i.test(entry.licenseFile) ? entry.licenseFile : undefined;
      return { name, licenses: entry.licenses, texts: file === undefined ? [] : [readFileSync(file, 'utf8').trim()] };
    });
}

/** The crates built into the application: name and version, license and the texts of its license files. */
function crates() {
  const metadata = run('cargo', ['metadata', '--format-version', '1', '--locked']);
  const byId = new Map(metadata.packages.map((each) => [each.id, each]));
  const nodes = new Map(metadata.resolve.nodes.map((each) => [each.id, each]));
  const members = new Set(metadata.workspace_members);
  const seen = new Set();
  const stack = [...members];
  while (stack.length > 0) {
    const id = stack.pop();
    if (seen.has(id)) {
      continue;
    }
    seen.add(id);
    for (const dep of nodes.get(id)?.deps ?? []) {
      if (dep.dep_kinds.some((kind) => kind.kind === null)) {
        stack.push(dep.pkg);
      }
    }
  }
  return [...seen]
    .filter((id) => !members.has(id))
    .map((id) => byId.get(id))
    .sort((one, other) => one.name.localeCompare(other.name) || one.version.localeCompare(other.version))
    .map((crate) => {
      const folder = dirname(crate.manifest_path);
      const files = readdirSync(folder)
        .filter((name) => /^(licen[cs]e|copying|notice|copyright)/i.test(name))
        .sort();
      return {
        name: `${crate.name}@${crate.version}`,
        licenses: crate.license ?? (crate.license_file === null ? 'UNKNOWN' : 'see its license file'),
        texts: files.map((name) => readFileSync(join(folder, name), 'utf8').trim()),
      };
    });
}

const written = new Map();
const parts = ['Datardo includes the following packages and crates, under these licenses.', ''];
const all = [...packages(), ...crates()];
for (const entry of all) {
  parts.push(`${entry.name}: ${entry.licenses}`);
  for (const text of entry.texts) {
    const first = written.get(text);
    if (first === undefined) {
      written.set(text, entry.name);
      parts.push('', text);
    } else {
      parts.push('', `The text of the license is that of ${first}, above.`);
    }
  }
  parts.push('', '-'.repeat(78), '');
}
writeFileSync(join(root, 'resources', 'notices.txt'), parts.join('\n'), 'utf8');
process.stdout.write(`wrote resources/notices.txt (${all.length} packages and crates)\n`);
