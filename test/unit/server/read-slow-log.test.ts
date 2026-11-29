import { describe, expect, it } from 'vitest';
import { thresholdLine } from '../../../src/features/server/slow-log';
import { refusedPart } from './context';

describe('server.read-slow-log', () => {
  it('a threshold of 10000 is 10 ms; 0, every command; -1, off', () => {
    const line = (microseconds: number) => thresholdLine({ kind: 'read', value: { microseconds } });
    expect(line(10000)).toBe(
      'The server logs the commands that take longer than 10 ms (slowlog-log-slower-than 10000).',
    );
    expect(line(0)).toBe('The server logs every command (slowlog-log-slower-than 0).');
    expect(line(-1)).toBe('The slow log is off (slowlog-log-slower-than -1): no command is logged.');
  });

  it('CONFIG GET refused says the threshold is not known, with its sentence', () => {
    expect(thresholdLine(refusedPart('CONFIG GET', "ERR unknown command 'CONFIG'"))).toBe(
      "The threshold is not known: This server does not allow CONFIG GET: ERR unknown command 'CONFIG'",
    );
  });
});
