/**
 * What the cards of the undo history share: an operation as `undo/index.json` lists it, the records of its file, the
 * fingerprints the main process computes, and the `datardo.undo` settings.
 *
 * Fingerprints are SHA-1 digests of a document's BSON bytes or of a key's dump. The features cannot compute them (no
 * BSON serializer and no hash here, R1.5): the main process does, and gives them with what it read. The stored shapes
 * are mirrored by `src/storage/undo.ts`, which may not import this folder (R1.3).
 */
import type { EngineName, Json } from '../../shared/engine-request';
import type { SettingsState } from '../../shared/state/settings';
import type { UndoEntry } from '../../shared/state/undo';
import type { Target } from '../../shared/target';
import { setting } from '../settings/read';

/** The identifier of an operation of the undo history, which also names its file. */
export type { OperationId, UndoEntry } from '../../shared/state/undo';

/** The SHA-1 of a document's BSON bytes, or of a key's dump, in base64, as the main process computes it. */
export type Fingerprint = string & { readonly __brand: 'Fingerprint' };

/** A key's name: its bytes in base64, so that a name that is not text survives (R5.5). */
export type KeyName = string & { readonly __brand: 'KeyName' };

/** What is kept of a key before a write: its dump in base64, its `PTTL` (-1: no expiry) and its `TYPE`. */
export interface KeyImage {
  readonly dump: string;
  readonly pttl: number;
  readonly type: string;
}

/** What is kept of a key after a write: the SHA-1 of its dump, and when its expiry falls (none: no expiry). */
export interface KeyFingerprint {
  readonly sha1: Fingerprint;
  readonly expiresAt: number | null;
}

/** A document of an operation: as it was before (`null`: the write inserted it), and its fingerprint after. */
export interface DocumentRecord {
  readonly id: Json;
  readonly before: Json | null;
  /** `null` when the document no longer exists after the write. */
  readonly after: Fingerprint | null;
}

/** A key of an operation: as it was before (`null`: the write created it), and its fingerprint after. */
export interface KeyRecord {
  readonly key: KeyName;
  readonly before: KeyImage | null;
  readonly after: KeyFingerprint | null;
}

/** The records of an operation's file: documents, or keys. */
export type OperationRecords =
  | { readonly kind: 'documents'; readonly docs: readonly DocumentRecord[] }
  | { readonly kind: 'keys'; readonly keys: readonly KeyRecord[] };

/** What an operation is on (glossary, "target (of an operation)"). */
export type OperationTarget = Extract<Target, { readonly kind: 'collection' } | { readonly kind: 'redis-database' }>;

/** The target of an operation. */
export function entryTarget(entry: UndoEntry): OperationTarget {
  return entry.engine === 'mongodb'
    ? { kind: 'collection', connection: entry.connection, database: entry.database, collection: entry.collection }
    : { kind: 'redis-database', connection: entry.connection, database: entry.database };
}

/** The target without the connection: `shop.orders`, `db0`. */
export function placeText(entry: UndoEntry): string {
  return entry.engine === 'mongodb' ? `${entry.database}.${entry.collection}` : `db${String(entry.database)}`;
}

/** The target with the connection: `Local › shop.orders`, `Cache local › db0`. */
export function whereText(connectionName: string, entry: UndoEntry): string {
  return `${connectionName} › ${placeText(entry)}`;
}

/** The `datardo.undo` settings, as the cards of this area read them. */
export interface UndoSettings {
  readonly enabled: boolean;
  readonly maxDocumentsPerOperation: number;
  readonly maxOperationBytes: number;
  /** `datardo.undo.maxSizeMb`, in bytes. */
  readonly maxBytes: number;
  readonly maxDays: number;
  readonly maxEntries: number;
}

/** One megabyte, as the settings count it. */
export const megabyte = 1024 * 1024;

/** A limit of `undo.limits`: a value that is not a number of 0 or more takes the default. */
function limitValue(settings: SettingsState, name: string, fallback: number): number {
  const value = settings.stored[name];
  return typeof value === 'number' && Number.isFinite(value) && value >= 0 ? value : fallback;
}

/** The `datardo.undo` settings now. */
export function undoSettings(settings: SettingsState): UndoSettings {
  return {
    enabled: setting(settings, 'datardo.undo.enabled'),
    maxDocumentsPerOperation: setting(settings, 'datardo.undo.maxDocumentsPerOperation'),
    maxOperationBytes: setting(settings, 'datardo.undo.maxOperationSizeMb') * megabyte,
    maxBytes: limitValue(settings, 'datardo.undo.maxSizeMb', 100) * megabyte,
    maxDays: limitValue(settings, 'datardo.undo.maxDays', 7),
    maxEntries: limitValue(settings, 'datardo.undo.maxOperations', 200),
  };
}

/** The engine's word for what an operation keeps: documents, or keys. */
export function unitOf(engine: EngineName): 'document' | 'key' {
  return engine === 'mongodb' ? 'document' : 'key';
}

/** The text that names a value whatever its type, written the same each time: to compare `_id`s with their type. */
export function sameValueKey(value: unknown): string {
  return JSON.stringify(value);
}

/** The bytes of a key's name, or of a dump. */
export function bytesOfBase64(base64: string): Uint8Array {
  return Uint8Array.from(atob(base64), (character) => character.charCodeAt(0));
}

/** How many bytes a text in base64 holds. */
export function base64Bytes(base64: string): number {
  const padding = base64.endsWith('==') ? 2 : base64.endsWith('=') ? 1 : 0;
  return Math.max(0, (base64.length / 4) * 3 - padding);
}

const strictText = new TextDecoder('utf-8', { fatal: true });

/** A key's name as shown: its text, or `\xNN` for each byte when it is not UTF-8. */
export function keyNameText(name: KeyName): string {
  const bytes = bytesOfBase64(name);
  try {
    return strictText.decode(bytes);
  } catch {
    // Not UTF-8: each byte is shown, so that the name is still told apart from the others.
    return Array.from(bytes, (byte) => `\\x${byte.toString(16).padStart(2, '0')}`).join('');
  }
}
