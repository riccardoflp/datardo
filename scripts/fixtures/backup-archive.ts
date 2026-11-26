// Writes the fixture of the Rust tests of the archives of backups: node scripts/run-ts.mjs "$PWD" scripts/fixtures/backup-archive.ts core/features/tests/fixtures/backup
// then: npx prettier --write core/features/tests/fixtures/backup
/**
 * Writes the bytes the TypeScript of `backup.archive-write` gives for the archives of `test/unit/backup/archive.test.ts`,
 * with the documents they hold as `BSON.serialize` stores them and the archives gzipped as `gzipSync` does, so that
 * the Rust port writes the same bytes and reads them back. Every byte string is base64.
 */
import { writeFileSync } from 'node:fs';
import { gzipSync } from 'node:zlib';
import { BSON } from 'mongodb';
import {
  archivePrelude,
  checksumOf,
  collectionSection,
  joinBytes,
  namespaceHeader,
  terminator,
} from '../../src/features/backup/archive-write';
import { collectionMetadata } from '../../src/features/backup/folder-layout';
import type { ArchiveCollection } from '../../src/features/backup/types';

const out = process.argv[process.argv.length - 1] ?? '.';
const { EJSON } = BSON;
const encoder = new TextEncoder();

function stored(text: string): Uint8Array {
  return BSON.serialize(EJSON.parse(text, { relaxed: false }) as BSON.Document);
}

function base64(bytes: Uint8Array): string {
  return Buffer.from(bytes).toString('base64');
}

function entry(database: string, collection: string, type = 'collection'): ArchiveCollection {
  return { database, collection, type, metadata: collectionMetadata({ name: collection, type }, []) };
}

const things = [stored('{"_id": 1}'), stored('{"_id": 2}'), stored('{"_id": 3}')];
const [x1, x2, y, z] = [stored('{"_id":"x1"}'), stored('{"_id":"x2"}'), stored('{"_id":"y"}'), stored('{"_id":"z"}')];
const nine = stored('{"_id": 9}');

const thingsArchive = joinBytes([
  archivePrelude('8.2.0', [entry('shop', 'things'), entry('shop', 'recent', 'view')]),
  ...collectionSection('shop', 'things', things),
  ...collectionSection('shop', 'recent', []),
]);

const alternating = joinBytes([
  archivePrelude('8.2.0', [entry('d', 'a'), entry('d', 'b')]),
  namespaceHeader('d', 'a'),
  x1,
  x2,
  terminator,
  namespaceHeader('d', 'b'),
  y,
  terminator,
  namespaceHeader('d', 'a'),
  z,
  terminator,
  namespaceHeader('d', 'b', checksumOf([y])),
  terminator,
  namespaceHeader('d', 'a', checksumOf([x1, x2, z])),
  terminator,
]);

const threeCollections = joinBytes([
  archivePrelude('8.2.0', [entry('shop', 'things'), entry('logs', 'events.2024'), entry('shop', 'empty')]),
  ...collectionSection('shop', 'things', things),
  ...collectionSection('logs', 'events.2024', [nine]),
  ...collectionSection('shop', 'empty', []),
]);

const changedDocuments = things.map((bytes, index) =>
  index === 1 ? Uint8Array.from(bytes, (byte, at) => (at === 10 ? byte + 1 : byte)) : bytes,
);
const changed = joinBytes([
  archivePrelude('8.2.0', [entry('shop', 'things')]),
  namespaceHeader('shop', 'things'),
  ...changedDocuments,
  terminator,
  namespaceHeader('shop', 'things', checksumOf(things)),
  terminator,
]);

const pipeline = [{ $limit: { $numberLong: '5' } }];
const view: ArchiveCollection = {
  database: 'shop',
  collection: 'recent',
  type: 'view',
  metadata: collectionMetadata({ name: 'recent', type: 'view', options: { viewOn: 'orders', pipeline } }, []),
};

const unicode: ArchiveCollection = {
  database: 'café',
  collection: 'naïve "quoted"\n',
  type: 'collection',
  metadata: collectionMetadata(
    { name: 'naïve "quoted"\n', type: 'collection', options: { size: 1.5, max: 1e21, note: 'é\u0001 ' }, uuid: 'ab' },
    [{ v: { $numberInt: '2' }, key: { _id: { $numberInt: '1' } }, name: '_id_', ns: 'café.naïve' }],
  ),
};

const fixture = {
  things: things.map(base64),
  alternatingDocuments: [x1, x2, y, z].map(base64),
  nine: base64(nine),
  thingsArchive: base64(thingsArchive),
  thingsArchiveGzip: base64(new Uint8Array(gzipSync(thingsArchive))),
  thingsBsonGzip: base64(new Uint8Array(gzipSync(joinBytes(things)))),
  alternating: base64(alternating),
  threeCollections: base64(threeCollections),
  changed: base64(changed),
  thingsPrelude: base64(archivePrelude('8.2.0', [entry('shop', 'things')])),
  viewPrelude: base64(archivePrelude('8.2.0', [view])),
  unicodePrelude: base64(archivePrelude('', [unicode])),
  recentEnd: base64(namespaceHeader('shop', 'recent', 0n)),
  checksums: {
    digits: checksumOf([encoder.encode('123456789')]).toString(),
    things: checksumOf(things).toString(),
    words: checksumOf([encoder.encode('hello, archive')]).toString(),
  },
};

writeFileSync(`${out}/archive.json`, `${JSON.stringify(fixture, null, 2)}\n`);
