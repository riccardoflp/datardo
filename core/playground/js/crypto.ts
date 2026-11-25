/**
 * `randomBytes` of `node:crypto` as the runtime uses it (new `ObjectId`s and `UUID`s), in QuickJS: the bytes come
 * from the system through the host, and read as Node's `Buffer` reads them.
 */
import { host } from './host';

const base64Digits = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';

/** Bytes with the methods of `Buffer` the runtime calls. */
export class Bytes extends Uint8Array {
  /** The unsigned big-endian number of `length` bytes from `offset`. */
  readUIntBE(offset: number, length: number): number {
    let value = 0;
    for (let index = offset; index < offset + length; index += 1) {
      value = value * 256 + (this[index] ?? 0);
    }
    return value;
  }

  /** The bytes as hexadecimal digits or as base64. */
  override toString(encoding?: string): string {
    if (encoding === 'hex') {
      return Array.from(this, (byte) => byte.toString(16).padStart(2, '0')).join('');
    }
    if (encoding === 'base64') {
      return base64(this);
    }
    return super.toString();
  }
}

function base64(bytes: Uint8Array): string {
  let out = '';
  for (let index = 0; index < bytes.length; index += 3) {
    const first = bytes[index] ?? 0;
    const second = bytes[index + 1];
    const third = bytes[index + 2];
    const group = (first << 16) | ((second ?? 0) << 8) | (third ?? 0);
    out += base64Digits.charAt((group >> 18) & 63);
    out += base64Digits.charAt((group >> 12) & 63);
    out += second === undefined ? '=' : base64Digits.charAt((group >> 6) & 63);
    out += third === undefined ? '=' : base64Digits.charAt(group & 63);
  }
  return out;
}

/** `size` random bytes. */
export function randomBytes(size: number): Bytes {
  const bytes = new Bytes(size);
  bytes.set(host.random(size));
  return bytes;
}
