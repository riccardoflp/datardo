/**
 * Feature: server.largest-keys
 *
 * What the window keeps and draws of a search of the largest keys of a database. The core makes its calls (`SCAN`,
 * `MEMORY USAGE` of the keys it returned, `TYPE` of the ranking at the end), one after the other, and sends after each
 * the counters of the line and the ranking when it changed (`core/features/src/server/largest_keys.rs`, D84). Also
 * what Go to's **Find largest keys** asks the page.
 */
import { groupThousands } from '../../shared/text-units';
import type { Ranking } from './rank-keys';
import type { KeyspaceDatabase } from './read-info';
import { commandLine } from './read-slow-log';
import { text } from './text';
import { argsOf, textArg, type Unavailable } from './types';

/** The key of `state.runner.remembered` under which Go to's **Find largest keys** asks the page to search. */
export const largestKeysAsk = 'server.largest-keys';

/** What Go to's **Find largest keys** asks the page of the connection: a search, asked at a time. */
export interface LargestKeysAsk {
  readonly connection: string;
  readonly asked: number;
}

/** A search asked of the page, from what `state.runner.remembered` holds; `undefined` when it holds none. */
export function largestKeysAskOf(remembered: unknown): LargestKeysAsk | undefined {
  const connection = textArg(remembered, 'connection');
  const asked = argsOf(remembered)['asked'];
  return connection === '' || typeof asked !== 'number' ? undefined : { connection, asked };
}

/** How a run ended: every key examined, a bound reached, cancelled, or a command the server refused. */
export type SearchEnd = 'all' | 'bound' | 'cancelled' | 'unavailable';

/** A search of one database, as the window keeps it from what the core sent. Never kept with the tab. */
export interface LargestKeysSearch {
  readonly database: number;
  /** The `keys` of the database in `INFO` when the search started: the number after *about*. */
  readonly aboutKeys?: number;
  /** The ranking so far, as the core ranked it. */
  readonly ranking: Ranking;
  /** The keys `SCAN` returned, in every run. */
  readonly returned: number;
  /** How long this run has gone on, in ms, at its last call. */
  readonly runMs: number;
  /** The calls of the search the window has: a step it already has is left. */
  readonly calls: number;
  /** How the run ends once the types are read: what it ends as when `TYPE` cannot be read. */
  readonly ending?: 'all' | 'bound';
  readonly ended?: SearchEnd;
  readonly unavailable?: Unavailable;
  /** The type of each key found, by the hexadecimal of its name; absent until `TYPE` answered. */
  readonly types?: Readonly<Record<string, string>>;
}

/** The line over the table: work in progress, how far the search went, or the sentence of a refused command. */
export function searchLine(search: LargestKeysSearch): string {
  const database = `db${String(search.database)}`;
  const about = search.aboutKeys === undefined ? text.missing : groupThousands(search.aboutKeys);
  const seconds = (search.runMs / 1000).toFixed(1);
  const failed = search.ranking.failed > 0 ? ` ${text.largestKeys.failed(search.ranking.failed)}` : '';
  if (search.ended === undefined) {
    return text.largestKeys.progress(database, search.returned, about);
  }
  switch (search.ended) {
    case 'all':
      return search.returned === 0
        ? text.largestKeys.noKeys(database)
        : `${text.largestKeys.all(search.returned, database, seconds)}${failed}`;
    case 'bound':
      return `${text.largestKeys.bound(search.returned, about, database, seconds)}${failed}`;
    case 'cancelled':
      return `${text.largestKeys.stopped(search.returned, about, database)}${failed}`;
    case 'unavailable':
      return search.unavailable?.sentence ?? '';
  }
}

/** A key's name as the table writes it: as text when it is UTF-8, as the console writes a string otherwise. */
export function keyName(name: Uint8Array): string {
  try {
    return new TextDecoder('utf-8', { fatal: true }).decode(name);
  } catch {
    // A name that is not valid UTF-8 is not an error: it is written with its bytes escaped.
    return commandLine([name]);
  }
}

/** The database the **Database** menu starts on: the one with the most keys. */
export function databaseWithMostKeys(databases: readonly KeyspaceDatabase[]): number | undefined {
  return databases.reduce<KeyspaceDatabase | undefined>(
    (most, each) => (most === undefined || (each.keys ?? 0) > (most.keys ?? 0) ? each : most),
    undefined,
  )?.database;
}
