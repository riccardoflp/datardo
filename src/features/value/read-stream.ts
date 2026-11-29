/**
 * Feature: value.read-stream — what the window draws of the entries of a stream, which the core reads a page at a
 * time (`core/features/src/value/read_stream.rs`, D84): the entries of a reply of `XRANGE` or `XREVRANGE`, the
 * **Time** column and the **Fields** column.
 */
import { shown } from './format';

/** The first part of an ID before the year 2000 (946,684,800,000 ms, Datardo's choice) is not a time. */
const earliestTime = 946_684_800_000;

/** An entry of a stream: its ID and its pairs, in their order, a name repeated as often as it is. */
export interface StreamEntry {
  readonly id: string;
  readonly fields: readonly (readonly [Uint8Array, Uint8Array])[];
}

function two(value: number): string {
  return String(value).padStart(2, '0');
}

/** The **Time** column: the first part of the ID as a local date and time, or `—` before the year 2000. */
export function entryTime(id: string): string {
  const time = Number(id.split('-')[0]);
  if (!Number.isFinite(time) || time < earliestTime) {
    return '—';
  }
  const date = new Date(time);
  const day = `${String(date.getFullYear())}-${two(date.getMonth() + 1)}-${two(date.getDate())}`;
  return `${day} ${two(date.getHours())}:${two(date.getMinutes())}:${two(date.getSeconds())}`;
}

/** The **Fields** column: the pairs on one line, each part in its compact form: `type=signup user=7`. */
export function fieldsLine(entry: StreamEntry): string {
  return entry.fields
    .map(([name, value]) => `${shown(name, undefined, 'compact').text}=${shown(value, undefined, 'compact').text}`)
    .join(' ');
}
