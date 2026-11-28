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
  it('can edit a string of 1,204 bytes loaded whole', () => {
    expect(readString.isEditable({ length: 1204, loaded: new Uint8Array(1204) })).toBe(true);
  });

  it('shows the first MB of a string of 3 MB read-only, with its note, and can edit it once whole', () => {
    const length = 3 * 1_048_576;
    const load = { length, loaded: new Uint8Array(1_048_576) };
    expect(readString.isEditable(load)).toBe(false);
    expect(readString.canLoadWhole(load)).toBe(true);
    expect(readString.stringNote(load, 'full')).toBe('Showing the first 1 MB of 3 MB.');
    expect(readString.isEditable({ length, loaded: new Uint8Array(length) })).toBe(true);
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
});
