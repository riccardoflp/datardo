// Writes the JSON fixtures of the Rust GridFS tests: node scripts/run-ts.mjs "$PWD" scripts/fixtures/gridfs.ts core/features/tests/fixtures/gridfs
/**
 * Writes the fixture of the Rust port of the GridFS plans: for each case, the answers a feature of the area is
 * planned with and the outcome TypeScript gives, by the name of the case, so that the Rust test compares the whole
 * JSON, the texts of the steps included.
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import * as createBucket from '../../src/features/gridfs/create-bucket';
import * as deleteFile from '../../src/features/gridfs/delete';
import * as download from '../../src/features/gridfs/download';
import * as open from '../../src/features/gridfs/open';
import * as rename from '../../src/features/gridfs/rename';
import * as upload from '../../src/features/gridfs/upload';
import type { Json } from '../../src/shared/engine-request';
import type { Answers, Outcome } from '../../src/shared/feature';
import { contextOn, gridFile, local, logoId, onFs } from '../../test/unit/gridfs/context';

const out = process.argv[process.argv.length - 1] ?? '.';

function chosen(name: string, size: number, hex: string): Json {
  return { path: `C:\\Users\\ada\\${name}`, name, size, id: { $oid: hex } };
}

const logo = chosen('logo.png', 734_003, '65f1c0ffee0000000000b001');
const longId = { $binary: { base64: 'ASNFZ4mrze8BI0VniavN7w==', subType: '04' } };

interface Case {
  readonly feature: string;
  readonly answers: Answers;
  readonly plan: (answers: Answers) => Outcome;
}

const cases: Readonly<Record<string, Case>> = {
  'upload-replace': {
    feature: 'gridfs.upload',
    answers: {
      ...onFs(),
      files: [
        logo,
        chosen('b.png', 3_670_016, '65f1c0ffee0000000000b004'),
        chosen('empty', 0, '65f1c0ffee0000000000b003'),
      ],
      existing: { names: ['logo.png'], empty: true },
      'existing-choice': 'replace',
      replaced: [{ id: logoId, filename: 'logo.png' }],
    },
    plan: (answers) => upload.plan(contextOn('gridfs.upload'), answers),
  },
  'upload-question': {
    feature: 'gridfs.upload',
    answers: { ...onFs(), files: [logo], existing: { names: ['logo.png'], empty: false } },
    plan: (answers) => upload.plan(contextOn('gridfs.upload'), answers),
  },
  'create-bucket-question': {
    feature: 'gridfs.create-bucket',
    answers: { args: { connection: local.id, database: 'shop' } },
    plan: (answers) => createBucket.plan(contextOn('gridfs.create-bucket'), answers),
  },
  'rename-question': {
    feature: 'gridfs.rename',
    answers: { ...onFs({ id: logoId }), file: gridFile({ filename: 'a.b.é.png' }) },
    plan: (answers) => rename.plan(contextOn('gridfs.rename'), answers),
  },
  rename: {
    feature: 'gridfs.rename',
    answers: { ...onFs({ id: logoId }), file: gridFile(), name: 'brand.png' },
    plan: (answers) => rename.plan(contextOn('gridfs.rename'), answers),
  },
  delete: {
    feature: 'gridfs.delete',
    answers: { ...onFs({ id: logoId }), file: gridFile() },
    plan: (answers) => deleteFile.plan(contextOn('gridfs.delete'), answers),
  },
  download: {
    feature: 'gridfs.download',
    answers: { ...onFs({ id: logoId }), file: gridFile({ filename: 'reports/q1.pdf' }), path: '/home/ada/q1.pdf' },
    plan: (answers) => download.plan(contextOn('gridfs.download'), answers),
  },
  'open-long-id': {
    feature: 'gridfs.open',
    answers: {
      ...onFs({ id: longId, filename: 'report.pdf' }),
      file: gridFile({ _id: longId, filename: 'a:b|c.pdf' }),
      folder: 'C:\\Temp\\datardo-gridfs-Ab12Cd\\',
    },
    plan: (answers) => open.plan(contextOn('gridfs.open'), answers),
  },
};

const written = Object.fromEntries(
  Object.entries(cases).map(([name, each]) => [name, { answers: each.answers, outcome: each.plan(each.answers) }]),
);

mkdirSync(out, { recursive: true });
writeFileSync(`${out}/plans.json`, `${JSON.stringify(written, null, 2)}\n`);
