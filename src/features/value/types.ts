/**
 * What the cards of the value area share: the types of values, bytes read as UTF-8, the replies of Redis read as bytes
 * and numbers, and the names and fields of a key as text. Bytes are never assumed to be text (R5.5).
 */
import { byteUnits, type ByteUnit } from '../../shared/utf8';

export { byteUnits, type ByteUnit };

/** The six types whose values Datardo shows; `zset` is a sorted set. */
export type ValueType = 'string' | 'hash' | 'list' | 'set' | 'zset' | 'stream';

/** The six types, in the order the cards list them. */
export const valueTypes: readonly ValueType[] = ['string', 'hash', 'list', 'set', 'zset', 'stream'];

/** Whether `TYPE` answered one of the six types (not `none`, not a module's type). */
export function isValueType(type: string): type is ValueType {
  return (valueTypes as readonly string[]).includes(type);
}

/** The compact form shows the first 20 items (Datardo's choice). */
export const compactItems = 20;

/** Text as UTF-8 bytes. */
export function utf8(text: string): Uint8Array {
  return new TextEncoder().encode(text);
}

/** Whether two values have the same bytes. */
export function isSameBytes(one: Uint8Array, other: Uint8Array): boolean {
  return one.length === other.length && one.every((byte, index) => byte === other[index]);
}

/** Whether the bytes are strictly valid UTF-8. */
export function isUtf8(bytes: Uint8Array): boolean {
  return byteUnits(bytes).every((unit) => unit.kind === 'character');
}

/** A control character other than tab, line feed and carriage return: it reads as text and is not. */
export function isControl(codePoint: number): boolean {
  return (
    (codePoint <= 0x1f && codePoint !== 0x09 && codePoint !== 0x0a && codePoint !== 0x0d) ||
    (codePoint >= 0x7f && codePoint <= 0x9f)
  );
}

/** UTF-8 as text; a byte that starts no character is `�`. */
export function utf8Text(bytes: Uint8Array): string {
  return byteUnits(bytes)
    .map((unit) => (unit.kind === 'byte' ? '�' : String.fromCodePoint(unit.codePoint)))
    .join('');
}

/** The bytes without the start of a character that the end of a part cuts (at most 3 bytes). */
export function withoutCutCharacter(bytes: Uint8Array): Uint8Array {
  for (let back = 1; back <= Math.min(3, bytes.length); back += 1) {
    const byte = bytes[bytes.length - back] ?? 0;
    if ((byte & 0xc0) !== 0x80) {
      const wanted = byte >= 0xf0 ? 4 : byte >= 0xe0 ? 3 : byte >= 0xc0 ? 2 : 1;
      return wanted > back ? bytes.subarray(0, bytes.length - back) : bytes;
    }
  }
  return bytes;
}

/** A name in a message: its text when it is UTF-8 without control characters, each other byte as `\xNN`. */
export function nameText(bytes: Uint8Array): string {
  return byteUnits(bytes)
    .map((unit) =>
      unit.kind === 'byte' || isControl(unit.codePoint)
        ? Array.from(bytes.subarray(unit.start, unit.start + (unit.kind === 'byte' ? 1 : unit.length)), hexEscape).join(
            '',
          )
        : String.fromCodePoint(unit.codePoint),
    )
    .join('');
}

function hexEscape(byte: number): string {
  return `\\x${byte.toString(16).padStart(2, '0')}`;
}

/** Bytes as hexadecimal digits, the form bytes take inside JSON (`TabShows.keyHex`). */
export function hexOf(bytes: Uint8Array): string {
  return Array.from(bytes, (byte) => byte.toString(16).padStart(2, '0')).join('');
}

/** The fields of an object given as an answer or an argument; none for anything else. */
export function fieldsOf(value: unknown): Readonly<Record<string, unknown>> {
  return typeof value === 'object' && value !== null && !Array.isArray(value) && !(value instanceof Uint8Array)
    ? (value as Readonly<Record<string, unknown>>)
    : {};
}

/**
 * What is typed in **Filter fields** or **Filter members** as a pattern, as `key.pattern` makes one: empty is no
 * filter; a text with `*`, `?`, `[` or `\` is a pattern as typed; any other text is found anywhere, `*<text>*`.
 */
export function filterPattern(typed: string): string | undefined {
  if (typed === '') {
    return undefined;
  }
  return /[*?[\\]/u.test(typed) ? typed : `*${typed}*`;
}
