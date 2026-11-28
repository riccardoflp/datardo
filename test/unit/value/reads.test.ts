import { describe, expect, it } from 'vitest';
import * as count from '../../../src/features/value/count';
import * as readHash from '../../../src/features/value/read-hash';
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

describe('value.read-hash', () => {
  const context = keyContext('value.read-hash');

  it('scans user:7 with HSCAN user:7 0 COUNT 200, and parses the recorded reply', () => {
    expect(readCommands(readHash.request(context, {}))).toEqual(['HSCAN user:7 0 COUNT 200']);
    const scan = recordedRead('hash-scan');
    const page = readHash.parse(scan.replies, scan.args);
    expect('items' in page && page.items.map((each) => [text(each.field), text(each.value)])).toEqual([
      ['nickname', 'Ada'],
      ['name', 'Ada Lovelace'],
      ['age', '36'],
    ]);
  });

  it('filters with MATCH *nick*', () => {
    expect(readCommands(readHash.request(context, { filter: 'nick' }))).toEqual([
      'HSCAN user:7 0 MATCH *nick* COUNT 200',
    ]);
  });

  it('stops a run at 200 found, and Load more goes on from the cursor', () => {
    const items = Array.from({ length: 200 }, (_, index) => ({ field: utf8(`f${String(index)}`), value: utf8('v') }));
    const paused = readHash.afterScanPage(
      readHash.scanStart<readHash.HashField>(),
      { cursor: '4096', items },
      (each) => each.field,
    );
    expect(paused.ended).toBe('paused');
    expect(readHash.nextScanArgs(paused, '')).toBeUndefined();
    expect(readHash.nextScanArgs(readHash.nextRun(paused), '')).toEqual({ form: 'full', cursor: '4096', filter: '' });
  });

  it('stops a run that finds nothing after 100 calls, and offers Load more', () => {
    let state = readHash.scanStart<{ readonly field: Uint8Array }>();
    for (let call = 0; call < 100; call += 1) {
      state = readHash.afterScanPage(state, { cursor: '17', items: [] }, (each) => each.field);
    }
    expect(state.calls).toBe(100);
    expect(state.ended).toBe('paused');
  });

  it('reads the expiry of each field with HPTTL, from the recorded reply', () => {
    const expiry = recordedRead('hash-expiry');
    expect(readCommands(readHash.request(context, expiry.args))).toEqual(['HPTTL user:7 FIELDS 2 nickname name']);
    const parsed = readHash.parse(expiry.replies, expiry.args);
    const expiries = 'expiries' in parsed ? parsed.expiries : [];
    expect(expiries[0]).toBeGreaterThan(0);
    expect(expiries[1]).toBeUndefined();
  });

  it('lists an item returned by two replies once, a field of HSCAN as a member of SSCAN', () => {
    const name = (each: Uint8Array): Uint8Array => each;
    const first = readHash.afterScanPage(readHash.scanStart<Uint8Array>(), { cursor: '5', items: [utf8('red')] }, name);
    const second = readHash.afterScanPage(first, { cursor: '0', items: [utf8('red'), utf8('blue')] }, name);
    expect(second.items.map(text)).toEqual(['red', 'blue']);
    expect(second.ended).toBe('whole');
  });
});
