/**
 * What the cards of the keys area share (key.md, the lines every card shares): names as bytes and their text, the
 * types of keys and the type filter, and the names of databases.
 */
import { text } from './text';

/** A key's name: its bytes, never assumed to be UTF-8 (glossary, "key": `KeyRef`). */
export type KeyName = Uint8Array;

/** The six types of values Datardo shows, as `TYPE` answers them. */
export const knownTypes = ['string', 'hash', 'list', 'set', 'zset', 'stream'] as const;

/** A type of value Datardo shows. */
export type KnownType = (typeof knownTypes)[number];

/** The type of a key as `TYPE` answers it: one of the six, or the name a module gives (`ReJSON-RL`). */
export type KeyType = string;

/** The type filter of a keys tab: **All types**, or one of the six. */
export type TypeFilter = 'all' | KnownType;

/** Whether a type is one of the six Datardo shows. */
export function isKnownType(type: KeyType): type is KnownType {
  return (knownTypes as readonly string[]).includes(type);
}

/** The type as the table and the inspector island name it: **Hash**, **Sorted set**, or a module's name as it is. */
export function typeLabel(type: KeyType): string {
  return isKnownType(type) ? text.types[type] : type;
}

/** The type filter read from what a control sent; **All types** for anything else. */
export function typeFilterOf(value: unknown): TypeFilter {
  return typeof value === 'string' && isKnownType(value) ? value : 'all';
}

/** The bytes in lower-case hexadecimal: how a name crosses the bridge inside JSON arguments. */
export function hexOf(bytes: Uint8Array): string {
  return Array.from(bytes, (byte) => byte.toString(16).padStart(2, '0')).join('');
}

/** The bytes of a hexadecimal text, or `undefined` when it is not one. */
export function bytesOfHex(hex: string): Uint8Array | undefined {
  if (hex.length % 2 !== 0 || !/^[0-9a-fA-F]*$/u.test(hex)) {
    return undefined;
  }
  const bytes = new Uint8Array(hex.length / 2);
  for (let index = 0; index < bytes.length; index += 1) {
    bytes[index] = Number.parseInt(hex.slice(index * 2, index * 2 + 2), 16);
  }
  return bytes;
}

/** Text as the bytes of a name, in UTF-8: what the user types is sent as UTF-8. */
export function nameOfText(typed: string): KeyName {
  return new TextEncoder().encode(typed);
}

/** The name as text, when it is valid UTF-8 without control characters; `undefined` otherwise. */
export function textOfName(name: KeyName): string | undefined {
  let decoded: string;
  try {
    decoded = new TextDecoder('utf-8', { fatal: true }).decode(name);
  } catch {
    // Not UTF-8: the caller writes the bytes as value.quote does.
    return undefined;
  }
  return /[\p{Cc}]/u.test(decoded) ? undefined : decoded;
}

/** The name as the user reads it (key.md, "Names are bytes"): as text, or as `value.quote` writes it. */
export function nameText(name: KeyName): string {
  return textOfName(name) ?? quoted(name);
}

/** Whether a byte is written bare by `value.quote`: printable ASCII but the space, `"`, `'` and `\`. */
function isBareByte(byte: number): boolean {
  return byte >= 0x21 && byte <= 0x7e && byte !== 0x22 && byte !== 0x27 && byte !== 0x5c;
}

const escapes: Readonly<Record<number, string>> = { 0x22: '\\"', 0x5c: '\\\\', 0x0a: '\\n', 0x0d: '\\r', 0x09: '\\t' };

/** The length of the valid UTF-8 character above U+009F at `index`, or 0 when the byte is to be escaped. */
function characterLength(bytes: Uint8Array, index: number): number {
  const first = bytes[index] ?? 0;
  const length = first >= 0xf0 && first < 0xf5 ? 4 : first >= 0xe0 && first < 0xf0 ? 3 : first >= 0xc2 ? 2 : 0;
  if (length === 0 || first > 0xf4 || index + length > bytes.length) {
    return 0;
  }
  try {
    const character = new TextDecoder('utf-8', { fatal: true }).decode(bytes.subarray(index, index + length));
    return (character.codePointAt(0) ?? 0) > 0x9f ? length : 0;
  } catch {
    // Not a valid sequence: each of its bytes is written as \xHH.
    return 0;
  }
}

/**
 * Bytes as one argument of a command, in full, as a file and the clipboard hold it (`value.quote`, rules 1 to 3):
 * bare when every byte is printable ASCII other than the space and the quotes and it does not start with `#`;
 * otherwise in double quotes with `\"`, `\\`, `\n`, `\r`, `\t`, characters above U+009F as themselves and `\xHH`.
 * `value.quote` is M14's card: this is its rule for files, until that card is built.
 */
export function quoted(bytes: Uint8Array): string {
  if (bytes.length > 0 && bytes[0] !== 0x23 && bytes.every(isBareByte)) {
    return new TextDecoder().decode(bytes);
  }
  let written = '';
  let index = 0;
  while (index < bytes.length) {
    const byte = bytes[index] ?? 0;
    const length = byte >= 0x80 ? characterLength(bytes, index) : 0;
    if (length > 0) {
      written += new TextDecoder().decode(bytes.subarray(index, index + length));
      index += length;
      continue;
    }
    const escape = escapes[byte];
    written +=
      escape ?? (byte >= 0x20 && byte < 0x7f ? String.fromCharCode(byte) : `\\x${byte.toString(16).padStart(2, '0')}`);
    index += 1;
  }
  return `"${written}"`;
}

/** `db0`: a database as the confirmations, the notifications and the path name it. */
export function databaseName(database: number): string {
  return `db${String(database)}`;
}

/** The fields of a JSON object; empty for any other value. */
export function fieldsOf(value: unknown): Readonly<Record<string, unknown>> {
  return typeof value === 'object' && value !== null && !Array.isArray(value) ? (value as Record<string, unknown>) : {};
}
