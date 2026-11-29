/**
 * What the unit tests of the Server area build their inputs from: the connections Cache local (allows writes) and
 * Cache production (read-only), a context on one of them, replies recorded from Redis 7.4, the text of commands, and
 * the values the core sends the window for the replies of the server (the core reads them:
 * `core/features/src/server/read_*.rs`), written here from short texts.
 */
import type { ConnectionView } from '../../../src/shared/connection';
import type { RedisRequest } from '../../../src/shared/engine-request';
import type { Context, Outcome, Plan } from '../../../src/shared/feature';
import { connectionId, featureId } from '../../../src/shared/ids';
import type { AppState } from '../../../src/shared/state';
import type { ConfigParameter } from '../../../src/features/server/read-config';
import type { InfoReport, KeyspaceDatabase, ReplicaLine } from '../../../src/features/server/read-info';
import type { DatabaseTables, MemoryStats, MemoryValue } from '../../../src/features/server/read-memory';
import type { ServerClient } from '../../../src/features/server/read-clients';
import type { SlowLogEntry } from '../../../src/features/server/read-slow-log';
import type { NamedValue, Unavailable } from '../../../src/features/server/types';
import { unavailableSentence } from '../../../src/features/server/unavailable';
import { redisConnection, stateWith } from '../connection/context';
import { recordedBytes, recordedRedis } from '../tree/context';

export { recordedBytes, recordedRedis };

/** Cache local: a Redis connection that allows writes. */
export const cacheLocal: ConnectionView = redisConnection();

/** Cache production: a read-only Redis connection. */
export const cacheProduction: ConnectionView = redisConnection({
  id: connectionId('c-production'),
  name: 'Cache production',
  readOnly: true,
});

/** The app's state with both connections, connected, Cache local current. */
export function serverState(): AppState {
  const state = stateWith([cacheLocal, cacheProduction], {
    [cacheLocal.id]: 'connected',
    [cacheProduction.id]: 'connected',
  });
  return { ...state, nav: { ...state.nav, current: cacheLocal.id } };
}

/** A context of a feature started on a connection, at a fixed time. */
export function contextOn(feature: string, connection: ConnectionView = cacheLocal, state = serverState()): Context {
  return {
    feature: featureId(feature),
    now: 1_763_400_000_000,
    platform: 'windows',
    startedBy: 'user',
    target: { kind: 'connection', connection: connection.id },
    state,
  };
}

const decoder = new TextDecoder();
const encoder = new TextEncoder();

/** Text as the bytes of a reply. */
export function bytes(value: string): Uint8Array {
  return encoder.encode(value);
}

/** An error reply, as `parse` receives it in place of the reply of a request that failed. */
export function failed(message: string): { kind: 'error'; message: string } {
  return { kind: 'error', message };
}

/** A command as one line of text: `CLIENT KILL ID 42`. */
export function commandText(request: RedisRequest): string {
  return request.command.map((word) => decoder.decode(word)).join(' ');
}

/** The plan of an outcome, or a failure of the test. */
export function planOf(outcome: Outcome): Plan {
  if (outcome.kind !== 'run') {
    throw new Error(`Expected a plan, got ${outcome.kind}: ${JSON.stringify(outcome)}`);
  }
  return outcome.plan;
}

/** A time of the day of 19 November 2026, where the tests run. */
export function at(hours: number, minutes: number, seconds: number, day = 19): number {
  return new Date(2026, 10, day, hours, minutes, seconds).getTime();
}

/** A part the server refused, as the core sends it: the sentence of `server.unavailable` for `command`. */
export function refusedPart(command: string, error: string): { kind: 'unavailable'; unavailable: Unavailable } {
  return { kind: 'unavailable', unavailable: unavailableSentence(command, error) };
}

/** The pairs of a line `name=value name=value`, or `name=value,name=value`. */
function pairsOfLine(line: string, separator: string): readonly NamedValue[] {
  return line
    .split(separator)
    .filter((part) => part !== '')
    .map((part) => {
      const equals = part.indexOf('=');
      return equals < 0 ? ([part, ''] as const) : ([part.slice(0, equals), part.slice(equals + 1)] as const);
    });
}

const numberOf = (value: string | undefined): number | undefined =>
  value === undefined || !/^-?\d+(\.\d+)?$/u.test(value) ? undefined : Number(value);

const defined = (values: Readonly<Record<string, unknown>>): Readonly<Record<string, unknown>> =>
  Object.fromEntries(Object.entries(values).filter(([, value]) => value !== undefined));

/** What the core sends for the text of `INFO` (`server.read-info`), for the tests: its sections, databases, replicas. */
export function infoOf(info: string): { kind: 'read'; value: InfoReport } {
  const sections: { name: string; fields: Map<string, string> }[] = [];
  for (const line of info.split(/\r?\n/u).filter((each) => each.trim() !== '')) {
    if (line.startsWith('# ')) {
      sections.push({ name: line.slice(2).trim(), fields: new Map() });
      continue;
    }
    if (sections.length === 0) {
      sections.push({ name: '', fields: new Map() });
    }
    const colon = line.indexOf(':');
    sections.at(-1)?.fields.set(colon < 0 ? line : line.slice(0, colon), colon < 0 ? '' : line.slice(colon + 1));
  }
  const fields = (name: string): readonly NamedValue[] =>
    sections.filter((section) => section.name === name).flatMap((section) => [...section.fields]);
  const value = (pairs: readonly NamedValue[], name: string): string | undefined =>
    pairs.findLast(([each]) => each === name)?.[1];
  const databases = fields('Keyspace').flatMap(([name, line]): KeyspaceDatabase[] => {
    const match = /^db(\d+)$/u.exec(name);
    const pairs = pairsOfLine(line, ',');
    return match === null
      ? []
      : [
          {
            database: Number(match[1]),
            name,
            pairs,
            ...defined({
              keys: numberOf(value(pairs, 'keys')),
              expires: numberOf(value(pairs, 'expires')),
              averageTtlMs: numberOf(value(pairs, 'avg_ttl')),
            }),
          },
        ];
  });
  const replicas = fields('Replication').flatMap(([name, line]): ReplicaLine[] => {
    const pairs = pairsOfLine(line, ',');
    return /^slave\d+$/u.test(name)
      ? [
          {
            name,
            pairs,
            ...defined({
              ip: value(pairs, 'ip'),
              port: value(pairs, 'port'),
              state: value(pairs, 'state'),
              offset: numberOf(value(pairs, 'offset')),
              lag: numberOf(value(pairs, 'lag')),
            }),
          },
        ]
      : [];
  });
  const report = {
    sections: sections.map((each) => ({ name: each.name, fields: [...each.fields] })),
    databases,
    replicas,
  };
  return { kind: 'read', value: report };
}

const clientTexts = {
  address: 'addr',
  localAddress: 'laddr',
  name: 'name',
  user: 'user',
  flags: 'flags',
  command: 'cmd',
  libraryName: 'lib-name',
  libraryVersion: 'lib-ver',
} as const;

const clientNumbers = {
  database: 'db',
  ageSeconds: 'age',
  idleSeconds: 'idle',
  channels: 'sub',
  patterns: 'psub',
  shardChannels: 'ssub',
  queued: 'multi',
  memoryBytes: 'tot-mem',
  outputBytes: 'omem',
  protocol: 'resp',
} as const;

/** What the core sends for a line of `CLIENT LIST` (`server.read-clients`), for the tests; `own` is the page's id. */
export function clientOf(line: string, own?: string): ServerClient {
  const fields = pairsOfLine(line, ' ');
  const values = new Map(fields);
  const id = values.get('id') ?? '';
  return {
    ...(defined({
      ...Object.fromEntries(Object.entries(clientTexts).map(([name, field]) => [name, values.get(field)])),
      ...Object.fromEntries(Object.entries(clientNumbers).map(([name, field]) => [name, numberOf(values.get(field))])),
    }) as Omit<ServerClient, 'id' | 'fields' | 'own' | 'datardo'>),
    id,
    fields,
    own: own !== undefined && id === own,
    datardo: (values.get('name') ?? '').startsWith('datardo'),
  };
}

/** What the core sends for an entry of `SLOWLOG GET` (`server.read-slow-log`), its secrets already `***`. */
export function slowEntryOf(entry: {
  readonly id: number;
  readonly time: number;
  readonly microseconds: number;
  readonly words: readonly string[];
  readonly client: string;
  readonly name: string;
}): SlowLogEntry {
  return {
    id: entry.id,
    time: entry.time,
    microseconds: entry.microseconds,
    arguments: entry.words.map((word) => encoder.encode(word)),
    command: entry.words.join(' '),
    client: entry.client,
    clientName: entry.name,
  };
}

/** What the core sends for `MEMORY STATS` (`server.read-memory`): the values, and the tables of each `db.N`. */
export function memoryStatsOf(...values: readonly (readonly [string, MemoryValue])[]): MemoryStats {
  const databases = values.flatMap(([name, value]): DatabaseTables[] => {
    const match = /^db\.(\d+)$/u.exec(name);
    const pairs = Array.isArray(value) ? (value as readonly (readonly [string, MemoryValue])[]) : [];
    const number = (field: string) => pairs.find(([each]) => each === field)?.[1];
    return match === null
      ? []
      : [
          {
            database: Number(match[1]),
            ...(defined({ main: number('overhead.hashtable.main'), expires: number('overhead.hashtable.expires') }) as {
              main?: number;
              expires?: number;
            }),
          },
        ];
  });
  return { values, databases };
}

/** The parameters the tests write that are secrets. */
const secretParameters: ReadonlySet<string> = new Set(['requirepass', 'masterauth', 'tls-key-file-pass']);

/** What the core sends for `CONFIG GET *` (`server.read-config`): sorted by name, a secret that is set as `***`. */
export function parametersOf(...pairs: readonly (readonly [string, string])[]): readonly ConfigParameter[] {
  return pairs
    .map(([name, value]) => {
      const secret = secretParameters.has(name);
      return { name, value: secret && value !== '' ? '***' : value, secret };
    })
    .sort((one, other) => (one.name < other.name ? -1 : one.name > other.name ? 1 : 0));
}
