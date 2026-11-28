import { describe, expect, it } from 'vitest';
import * as count from '../../../src/features/value/count';
import * as readString from '../../../src/features/value/read-string';
import { keyContext, readCommands, utf8 } from './context';
import { recordedRead } from './replies';

const text = (value: Uint8Array): string => new TextDecoder().decode(value);

describe('value.count', () => {
  it('sends HLEN for a hash, and shows 2 fields', () => {
    const context = keyContext('value.count');
    expect(readCommands(count.request(context, { type: 'hash' }))).toEqual(['HLEN user:7']);
    expect(count.parse(recordedRead('count-hash').replies)).toEqual({ count: 3 });
    expect(count.countText('hash', 2)).toBe('2 fields');
  });

  it('counts each type with its command and its word', () => {
    const context = keyContext('value.count', { key: 'queue:mail' });
    expect(readCommands(count.request(context, { type: 'list' }))).toEqual(['LLEN queue:mail']);
    expect(readCommands(count.request(context, { type: 'string' }))).toEqual(['STRLEN queue:mail']);
    expect(readCommands(count.request(context, { type: 'zset' }))).toEqual(['ZCARD queue:mail']);
    expect(readCommands(count.request(context, { type: 'stream' }))).toEqual(['XLEN queue:mail']);
    expect(count.countText('list', 1)).toBe('1 element');
    expect(count.countText('string', 1204)).toBe('1,204 bytes');
    expect(count.countText('hash', 3)).toBe('3 fields');
  });

  it('writes the note of a filter and of the compact form', () => {
    expect(count.foundText('hash', 38, 1204)).toBe('38 fields found of 1,204');
    expect(count.firstItemsText('hash', 20, 1204)).toBe('First 20 of 1,204 fields.');
  });
});

describe('value.read-string', () => {
  const context = keyContext('value.read-string', { key: 'orders:blob' });

  it('reads a string of 1,204 bytes with STRLEN and GET, and it can be edited', () => {
    expect(readCommands(readString.request(context, {}))).toEqual(['STRLEN orders:blob']);
    expect(readCommands(readString.request(context, { length: 1204 }))).toEqual([
      'STRLEN orders:blob',
      'GET orders:blob',
    ]);
    expect(readString.isEditable({ length: 1204, loaded: new Uint8Array(1204) })).toBe(true);
  });

  it('parses the recorded replies of a whole string and of bytes that are not text', () => {
    const whole = recordedRead('string-whole');
    const part = readString.parse(whole.replies, whole.args);
    expect(part.length).toBe(5);
    expect(text(part.bytes ?? new Uint8Array())).toBe('hello');
    expect(part.changed).toBe(false);
    const raw = recordedRead('string-not-text');
    expect(Array.from(readString.parse(raw.replies, raw.args).bytes ?? [])).toEqual([0x00, 0xff, 0x41]);
  });

  it('reads the first MB of a string of 3 MB, read-only, with its note', () => {
    const length = 3 * 1_048_576;
    expect(readCommands(readString.request(context, { length }))).toEqual([
      'STRLEN orders:blob',
      'GETRANGE orders:blob 0 1048575',
    ]);
    const load = { length, loaded: new Uint8Array(1_048_576) };
    expect(readString.isEditable(load)).toBe(false);
    expect(readString.stringNote(load, 'full')).toBe('Showing the first 1 MB of 3 MB.');
  });

  it('loads more from where the first part ended, and is editable once whole', () => {
    const length = 3 * 1_048_576;
    let load: readString.StringLoad = { length, loaded: new Uint8Array(1_048_576) };
    const next = readString.nextPart(load);
    expect(next).toEqual({ form: 'full', length, offset: 1_048_576 });
    expect(readCommands(readString.request(context, next as never))).toEqual([
      'STRLEN orders:blob',
      'GETRANGE orders:blob 1048576 2097151',
    ]);
    for (const offset of [1_048_576, 2_097_152]) {
      load = readString.withPart(load, { length, offset, bytes: new Uint8Array(1_048_576), changed: false });
    }
    expect(readString.isEditable(load)).toBe(true);
    expect(readString.nextPart(load)).toBeUndefined();
  });

  it('offers no Load the whole value on a string of 20 MB', () => {
    const load = { length: 20 * 1_048_576, loaded: new Uint8Array(1_048_576) };
    expect(readString.canLoadWhole(load)).toBe(false);
    expect(readString.stringNote(load, 'full')).toBe('This value is 20 MB: Datardo edits strings of up to 16 MB.');
  });

  it('shows a part cut in the middle of é without its first byte, still as text', () => {
    const loaded = Uint8Array.from([...utf8('caf'), 0xc3]);
    const shownBytes = readString.bytesShown({ length: 5, loaded });
    expect(text(shownBytes)).toBe('caf');
  });

  it('reads the start of the string in the compact form', () => {
    expect(readCommands(readString.request(context, { form: 'compact' }))).toEqual([
      'STRLEN orders:blob',
      'GETRANGE orders:blob 0 4095',
    ]);
    const compact = recordedRead('string-compact');
    expect(text(readString.parse(compact.replies, compact.args).bytes ?? new Uint8Array())).toBe('hello');
  });

  it('reads the value again from the start when its length changed', () => {
    const part = readString.parse([7, utf8('changed')], { length: 3 * 1_048_576, offset: 1_048_576 });
    expect(part.changed).toBe(true);
  });
});
