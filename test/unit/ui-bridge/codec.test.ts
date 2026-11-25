import { describe, expect, it } from 'vitest';
import { bigintTag, bytesTag, decode, encode } from '../../../src/ui/bridge/codec';

describe('the codec of the bridge', () => {
  it('decodes bytes the core sends as a tagged object', () => {
    // The same bytes as the Rust test `bytes_cross_as_a_tagged_object_and_come_back`.
    expect(decode({ [bytesTag]: 'AJ+Slg==' })).toEqual(new Uint8Array([0, 159, 146, 150]));
  });

  it('decodes a bigint the core sends as its digits', () => {
    expect(decode({ [bigintTag]: '-9007199254740993' })).toBe(-9007199254740993n);
  });

  it('decodes the tagged objects wherever they are', () => {
    const received = {
      kind: 'read',
      result: { keys: [{ key: { [bytesTag]: 'YQ==' }, ttl: { [bigintTag]: '12' } }], count: 1 },
    };
    expect(decode(received)).toEqual({
      kind: 'read',
      result: { keys: [{ key: new Uint8Array([97]), ttl: 12n }], count: 1 },
    });
  });

  it('leaves an object with more than the tag as it is', () => {
    const value = { [bytesTag]: 'YQ==', other: 1 };
    expect(decode(value)).toEqual(value);
  });

  it('leaves a tag whose text is not digits as it is', () => {
    const value = { [bigintTag]: '12a' };
    expect(decode(value)).toEqual(value);
  });

  it('keeps the order of the keys of an object', () => {
    expect(Object.keys(decode({ z: 1, a: 2, m: 3 }) as object)).toEqual(['z', 'a', 'm']);
  });

  it('encodes the bytes of an intent', () => {
    const intent = {
      feature: 'key.delete',
      target: { kind: 'key', connection: 'c1', database: 0, key: new Uint8Array([0, 159, 146, 150]) },
    };
    expect(encode(intent)).toEqual({
      feature: 'key.delete',
      target: { kind: 'key', connection: 'c1', database: 0, key: { [bytesTag]: 'AJ+Slg==' } },
    });
  });

  it('encodes a bigint as its digits', () => {
    expect(encode([9007199254740993n])).toEqual([{ [bigintTag]: '9007199254740993' }]);
  });

  it('gives back what it encoded', () => {
    const bytes = new Uint8Array(70_000).map((_, index) => index % 256);
    const value = { args: { values: [bytes, -5n, 'text', 3, null, true] } };
    expect(decode(JSON.parse(JSON.stringify(encode(value))))).toEqual(value);
  });

  it('leaves plain JSON as it is', () => {
    const value = { a: [1, 'two', { three: null }], b: false };
    expect(encode(value)).toEqual(value);
    expect(decode(value)).toEqual(value);
  });
});
