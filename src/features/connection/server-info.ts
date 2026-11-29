/**
 * Feature: connection.server-info — reads the version of the server and what kind of deployment it is, for the
 * connection island, the test of the form, the Overview page and every feature that must know what the server can do.
 */
import type { MongoServerInfo, ServerInfo } from '../../shared/connection';

/** The numbers of a version, compared number by number: `6.2.0` is at least `[6, 2]`, `6.0.20` is not. */
export function isVersionAtLeast(version: string, least: readonly number[]): boolean {
  const numbers = version.split('.').map((part) => Number.parseInt(part, 10));
  for (const [index, wanted] of least.entries()) {
    const number = numbers[index] ?? 0;
    if (Number.isNaN(number) || number !== wanted) {
      return !Number.isNaN(number) && number > wanted;
    }
  }
  return true;
}

function topologyText(info: MongoServerInfo): string {
  switch (info.topology.kind) {
    case 'replica-set':
      return info.topology.name;
    case 'sharded':
      return 'sharded cluster';
    case 'standalone':
      return 'standalone';
  }
}

/** The version with its first two numbers: `8.0`, `7.4`. */
export function shortVersion(version: string): string {
  return version.split('.').slice(0, 2).join('.');
}

/** What the connection island shows: **MongoDB 8.0 · rs0**, **Redis 7.4 · replica**. */
export function serverText(info: ServerInfo): string {
  if (info.engine === 'mongodb') {
    return `MongoDB ${shortVersion(info.version)} · ${topologyText(info)}`;
  }
  return `${info.product} ${shortVersion(info.version)} · ${info.role?.kind === 'replica' ? 'replica' : 'standalone'}`;
}
