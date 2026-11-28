/**
 * `server.largest-keys` in the window: the search is a read the core carries call after call (`SCAN`, then `MEMORY
 * USAGE` of the keys it returned, and `TYPE` of the ranking at the end, D84), whose steps come as they are read and
 * which the window keeps and draws. **Examine 100,000 more** resumes it; **Cancel** stops it after the call in flight;
 * a newer search stops the older. Also what the inspector island reads of the key selected in its table
 * (`key.inspect:read`), and the search Go to asks for (**Find largest keys**).
 */
import type { InspectedKey } from '../../../features/key/inspect';
import {
  databaseWithMostKeys,
  largestKeysAsk,
  largestKeysAskOf,
  type LargestKeysSearch,
  type SearchEnd,
} from '../../../features/server/largest-keys';
import { emptyRanking, type Ranking } from '../../../features/server/rank-keys';
import { bytesOfHex, valueOf, type Unavailable } from '../../../features/server/types';
import { unavailableSentence } from '../../../features/server/unavailable';
import type { ReadDelta } from '../../../shared/bridge';
import { featureId } from '../../../shared/ids';
import type { AppState } from '../../../shared/state';
import { messageOf, startOn } from './server-reads';
import { changeServerTab, serverTabOf, type ServerTab } from './server-store';

/** What a step of the search sends (`LargestKeysDelta` of `core/features/src/server/largest_keys.rs`). */
interface LargestKeysDelta {
  /** The ranking so far, when the step measured keys: it comes whole, ranked. */
  readonly ranking?: Ranking;
  readonly returned: number;
  readonly runMs: number;
  readonly types?: Readonly<Record<string, string>>;
  readonly ending?: 'all' | 'bound';
  readonly ended?: SearchEnd;
  readonly unavailable?: Unavailable;
  readonly calls: number;
  /** The run of the tab it belongs to, as {@link startRun} numbered it. */
  readonly tabRun?: number;
}

/** The identifier of a tab's search: it starts with the tab's, so that the core drops it when the tab closes. */
function largestRead(tab: string): string {
  return `${tab}:largest-keys`;
}

/** Keeps a step of the search: one of an older run, or one the tab has already (the last also ends the read), is left. */
function applyStep(tab: string, delta: LargestKeysDelta): void {
  changeServerTab(tab, (before) => {
    const search = before.largest.search;
    if (search === undefined || delta.tabRun !== before.largest.run || delta.calls <= search.calls) {
      return before;
    }
    const after: LargestKeysSearch = {
      ...search,
      ranking: delta.ranking ?? search.ranking,
      returned: delta.returned,
      runMs: delta.runMs,
      calls: delta.calls,
      ...(delta.types === undefined ? {} : { types: delta.types }),
      ...(delta.ending === undefined ? {} : { ending: delta.ending }),
      ...(delta.ended === undefined ? {} : { ended: delta.ended }),
      ...(delta.unavailable === undefined ? {} : { unavailable: delta.unavailable }),
    };
    return { ...before, largest: { ...before.largest, search: after } };
  });
}

const suffix = ':largest-keys';
let hearing = false;

/** Hears the steps of the searches, once: each goes to the tab whose search it is. */
function hearSteps(): void {
  if (hearing) {
    return;
  }
  hearing = true;
  window.datardo.onRead((delta: ReadDelta) => {
    if (delta.read.endsWith(suffix) && delta.result !== null && typeof delta.result === 'object') {
      applyStep(delta.read.slice(0, -suffix.length), delta.result as LargestKeysDelta);
    }
  });
}

/**
 * Starts the search's read in the core, or resumes it, and follows how it ends. A read that failed ends the search
 * with its message, unless it was the `TYPE` at the end: the run then ends as it would have, with no types.
 */
async function continueSearch(tab: string, run: number, resume: boolean): Promise<void> {
  const state = serverTabOf(tab);
  const search = state?.largest.search;
  if (state === undefined || search === undefined || state.largest.run !== run) {
    return;
  }
  hearSteps();
  const result = await window.datardo.start({
    feature: featureId('server.largest-keys'),
    target: { kind: 'connection', connection: state.connection },
    place: 'toolbar',
    args: { connection: state.connection, database: search.database, tabRun: run },
    read: largestRead(tab),
    ...(resume ? { resume } : {}),
  });
  if (result.kind === 'read') {
    if (result.result !== null && typeof result.result === 'object') {
      applyStep(tab, result.result as LargestKeysDelta);
    }
    return;
  }
  if (result.kind === 'cancelled') {
    return;
  }
  changeServerTab(tab, (before) => {
    const current = before.largest.search;
    if (before.largest.run !== run || current === undefined || current.ended !== undefined) {
      return before;
    }
    const ended: LargestKeysSearch =
      current.ending === undefined
        ? { ...current, ended: 'unavailable', unavailable: unavailableSentence('', messageOf(result) ?? '') }
        : { ...current, ended: current.ending };
    return { ...before, largest: { ...before.largest, search: ended } };
  });
}

/** The database the search is on: the one chosen in the menu, else the one with the most keys. */
function databaseOf(state: ServerTab): number {
  const databases = valueOf(state.keyspace)?.databases ?? [];
  return state.largest.chosen ?? databaseWithMostKeys(databases) ?? 0;
}

/** Starts a run of the search, with the search the tab asks for. */
function startRun(tab: string, resume: boolean, change: (state: ServerTab) => LargestKeysSearch | undefined): void {
  let run = 0;
  changeServerTab(tab, (state) => {
    const search = change(state);
    run = state.largest.run + 1;
    if (search === undefined) {
      return state;
    }
    const { largest: _unselected, ...selected } = state.selected;
    return { ...state, selected, largest: { ...state.largest, run, search } };
  });
  void continueSearch(tab, run, resume);
}

/** **Find largest keys**: a new search of the database chosen, from cursor 0. */
export function findLargestKeys(tab: string): void {
  startRun(tab, false, (state) => {
    const database = databaseOf(state);
    const aboutKeys = valueOf(state.keyspace)?.databases.find((each) => each.database === database)?.keys;
    return {
      database,
      ...(aboutKeys === undefined ? {} : { aboutKeys }),
      ranking: emptyRanking,
      returned: 0,
      runMs: 0,
      calls: 0,
    };
  });
}

/** **Examine 100,000 more**: the core goes on from where the last run stopped, with the ranking so far. */
export function examineMoreKeys(tab: string): void {
  startRun(tab, true, (state) => {
    const search = state.largest.search;
    if (search?.ended !== 'bound' && search?.ended !== 'cancelled') {
      return undefined;
    }
    const { ended: _ended, ending: _ending, types: _types, ...rest } = search;
    return rest;
  });
}

/** **Cancel**: the core stops the search after the call in flight and keeps where it was; the ranking so far stays. */
export function cancelLargestKeys(tab: string): void {
  void window.datardo.stopRead(largestRead(tab), false);
  changeServerTab(tab, (state) => {
    const search = state.largest.search;
    return search === undefined
      ? state
      : {
          ...state,
          largest: {
            ...state.largest,
            run: state.largest.run + 1,
            search: search.ended === undefined ? { ...search, ended: 'cancelled' } : search,
          },
        };
  });
}

/** The **Database** menu: the database of the next search. */
export function chooseDatabase(tab: string, database: number): void {
  changeServerTab(tab, (state) => ({ ...state, largest: { ...state.largest, chosen: database } }));
}

/**
 * Follows **Find largest keys** of Go to, once, when it was asked for this tab's connection since the page was first
 * shown (with some slack, since Go to asks it just before the tab opens), and the databases are known.
 */
export function followAsk(tab: string, app: AppState): void {
  const state = serverTabOf(tab);
  const ask = largestKeysAskOf(app.runner.remembered[largestKeysAsk]);
  if (state === undefined || ask === undefined || ask.connection !== state.connection) {
    return;
  }
  const fresh = ask.asked >= state.createdAt - 10_000 && ask.asked !== state.largest.handledAsk;
  if (!fresh || state.keyspace === undefined) {
    return;
  }
  changeServerTab(tab, (now) => ({ ...now, largest: { ...now.largest, handledAsk: ask.asked } }));
  if (state.largest.search?.ended === undefined && state.largest.search !== undefined) {
    return;
  }
  findLargestKeys(tab);
}

/**
 * Reads what the inspector island shows of the key selected in the table of the largest keys. What it showed stays
 * until the read comes; a read of a key no longer selected is left.
 */
export async function readLargestKey(tab: string, keyHex: string): Promise<void> {
  const state = serverTabOf(tab);
  const search = state?.largest.search;
  if (state === undefined || search === undefined) {
    return;
  }
  const result = await startOn(state, 'key.inspect:read', 'table', {
    connection: state.connection,
    database: search.database,
    key: keyHex,
  });
  const readAt = Date.now();
  const key = result.kind === 'read' ? (result.result as InspectedKey | 'gone') : undefined;
  const read =
    key === undefined
      ? { kind: 'failed' as const, error: messageOf(result) ?? '' }
      : key === 'gone'
        ? { kind: 'gone' as const }
        : { kind: 'loaded' as const, key, readAt };
  changeServerTab(tab, (now) =>
    now.selected.largest === keyHex ? { ...now, largest: { ...now.largest, inspected: { key: keyHex, read } } } : now,
  );
}

/** The name of a key of the table, as bytes. */
export function keyOfHex(hex: string): Uint8Array {
  return bytesOfHex(hex);
}
