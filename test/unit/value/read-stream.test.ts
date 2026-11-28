import { describe, expect, it } from 'vitest';
import * as readStream from '../../../src/features/value/read-stream';
import { utf8 } from './context';

describe('value.read-stream', () => {
  it('shows the time of an ID in the local time zone, and — before the year 2000', () => {
    const date = new Date(1_700_000_000_000);
    const two = (value: number): string => String(value).padStart(2, '0');
    const local = `${String(date.getFullYear())}-${two(date.getMonth() + 1)}-${two(date.getDate())} ${two(date.getHours())}:${two(date.getMinutes())}:${two(date.getSeconds())}`;
    expect(readStream.entryTime('1700000000000-0')).toBe(local);
    expect(readStream.entryTime('5-0')).toBe('—');
  });

  it('shows type=signup user=7 in Fields', () => {
    const entry = { id: '1-0', fields: [[utf8('type'), utf8('signup')] as const, [utf8('user'), utf8('7')] as const] };
    expect(readStream.fieldsLine(entry)).toBe('type=signup user=7');
  });
});
