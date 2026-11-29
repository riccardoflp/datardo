import { describe, expect, it } from 'vitest';
import { isVersionAtLeast, serverText, shortVersion } from '../../../src/features/connection/server-info';
import type { ServerInfo } from '../../../src/shared/connection';

describe('connection.server-info', () => {
  it('Redis: versions are compared number by number', () => {
    expect(isVersionAtLeast('6.2.0', [6, 2])).toBe(true);
    expect(isVersionAtLeast('7.4.1', [6, 2])).toBe(true);
    expect(isVersionAtLeast('6.0.20', [6, 2])).toBe(false);
    expect(isVersionAtLeast('10.0.0', [6, 2])).toBe(true);
  });

  it('the connection island shows the first two numbers of the version', () => {
    const standalone: ServerInfo = {
      engine: 'mongodb',
      version: '7.0.12',
      topology: { kind: 'standalone' },
      hosts: [],
    };
    const replicaSet: ServerInfo = { ...standalone, version: '8.2.1', topology: { kind: 'replica-set', name: 'rs0' } };
    const sharded: ServerInfo = { ...standalone, version: '8.2.1', topology: { kind: 'sharded' } };
    expect(shortVersion('7.0.12')).toBe('7.0');
    expect(serverText(standalone)).toBe('MongoDB 7.0 · standalone');
    expect(serverText(replicaSet)).toBe('MongoDB 8.2 · rs0');
    expect(serverText(sharded)).toBe('MongoDB 8.2 · sharded cluster');
    const valkey: ServerInfo = { engine: 'redis', product: 'Valkey', version: '8.0.1', redisVersion: '7.2.4' };
    expect(serverText(valkey)).toBe('Valkey 8.0 · standalone');
    expect(
      serverText({ ...valkey, product: 'Redis', role: { kind: 'replica', masterHost: 'a', masterPort: '6390' } }),
    ).toBe('Redis 8.0 · replica');
  });
});
