import { describe, expect, it } from 'vitest';
import { infoField, infoNumber } from '../../../src/features/server/read-info';
import { view as overview } from '../../../src/features/server/overview';
import { view as replication } from '../../../src/features/server/replication';
import { cacheLocal, infoOf, refusedPart } from './context';

describe('server.read-info', () => {
  it('a field is read from the last section that has it, and as a number only when it is one', () => {
    const report = infoOf(
      '# Server\r\nredis_version:7.2.4\r\nredis_mode:standalone\r\n# Stats\r\nexpired_keys:1\r\n',
    ).value;
    expect(infoField(report, 'redis_version')).toBe('7.2.4');
    expect(infoNumber(report, 'expired_keys')).toBe(1);
    expect(infoNumber(report, 'redis_mode')).toBeUndefined();
    expect(infoField(report, 'used_memory')).toBeUndefined();
  });

  it('a reply with no # Keyspace lines gives no databases, and the Overview says No keys.', () => {
    const info = infoOf('# Server\r\nredis_version:7.4.1\r\n\r\n# Keyspace\r\n');
    expect(overview({ connection: cacheLocal.id, info, now: 0 }).noKeys).toBe('No keys.');
  });

  it('a server that refuses INFO gives both sections the sentence of server.unavailable and no values', () => {
    const info = refusedPart('INFO', "NOPERM User app has no permissions to run the 'info' command");
    expect(overview({ connection: cacheLocal.id, info, now: 0 })).toEqual({
      error: "INFO needs a user that may run it: NOPERM User app has no permissions to run the 'info' command",
      tiles: [],
    });
    expect(replication({ info })).toEqual({
      error: "INFO needs a user that may run it: NOPERM User app has no permissions to run the 'info' command",
      tiles: [],
    });
  });
});
