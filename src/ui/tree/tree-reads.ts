/**
 * The reads of the tree island, started through the bridge and kept in the window's memory of the island: a refresh
 * (`tree.refresh`), which reads the databases when a connection is connected and what a database holds when it is
 * expanded, then the counts of the collections it listed (`tree.count`); the calls of a scan one after the other until
 * its run ends (`tree.scan-namespaces`), and **Load more**; and the collections the filter needs (`tree.filter`). The
 * refresh and the scans go on in the core (D84), each under its own identifier, and send each step as it is read; the
 * window only keeps what they give.
 */
import { withCounts } from '../../features/tree/count';
import {
  notRefreshed,
  refreshArgs,
  refreshed,
  refreshReads,
  whileRefreshing,
  type RefreshedRead,
  type RefreshScope,
} from '../../features/tree/refresh';
import { loadingMore, scanningAfter, scanStopped, type ScanPage } from '../../features/tree/scan-namespaces';
import { databasesToList } from '../../features/tree/show';
import { nodeId, type ScanState, type TreeIsland } from '../../features/tree/types';
import type { IntentResult, ReadDelta } from '../../shared/bridge';
import type { Json } from '../../shared/engine-request';
import { featureId, type ConnectionId } from '../../shared/ids';
import type { AppState } from '../../shared/state';
import { savedConnection } from '../../shared/state/connections';
import { changeIsland, treeOf } from './tree-store';

/** Starts a read of the tree on a connection, from the tree island, under its identifier in the core. */
async function startRead(feature: string, connection: ConnectionId, args: Json, read: string): Promise<IntentResult> {
  return window.datardo.start({
    feature: featureId(feature),
    target: { kind: 'connection', connection },
    place: 'tree',
    args,
    read,
  });
}

/** What each read of the tree does with the steps the core sends, by the identifier of the read. */
const hearers = new Map<string, (step: object) => void>();
let hearing = false;

/** Hears the steps of a read of the tree: the last read started under an identifier takes them. */
function hear(read: string, apply: (step: object) => void): void {
  hearers.set(read, apply);
  if (hearing) {
    return;
  }
  hearing = true;
  window.datardo.onRead((delta: ReadDelta) => {
    if (delta.result !== null && typeof delta.result === 'object') {
      hearers.get(delta.read)?.(delta.result);
    }
  });
}

/** The message of a read that ended without a result, or nothing when it was cancelled or connected first. */
function messageOf(result: IntentResult): string | undefined {
  return result.kind === 'failed' || result.kind === 'refused' ? result.message : undefined;
}

/** The run of each scan, by connection and database: a newer run (a refresh, **Load more**) stops an older one. */
const scanRuns = new Map<string, number>();

function nextRun(connection: ConnectionId, database: number): number {
  const key = `${connection} ${String(database)}`;
  const run = (scanRuns.get(key) ?? 0) + 1;
  scanRuns.set(key, run);
  return run;
}

function isRunning(connection: ConnectionId, database: number, run: number): boolean {
  return scanRuns.get(`${connection} ${String(database)}`) === run;
}

function withScan(island: TreeIsland, database: number, scan: ScanState): TreeIsland {
  return { ...island, redis: { ...island.redis, scans: { ...island.redis.scans, [String(database)]: scan } } };
}

/** What a call of a scan sends (`next` of `core/features/src/tree/scan_namespaces.rs`). */
interface ScanStep extends ScanPage {
  readonly call: number;
  readonly scanRun?: number;
}

/** The identifier of the scan of a database of a connection. */
function scanRead(connection: ConnectionId, database: number): string {
  return `tree:${connection}:scan:${String(database)}`;
}

/** The last call of each scan's run that the island keeps: a call kept already (the last also ends the read) is left. */
const scanCalls = new Map<string, number>();

function applyScanStep(connection: ConnectionId, database: number, run: number, step: ScanStep): void {
  const key = `${connection} ${String(database)}`;
  if (step.scanRun !== run || !isRunning(connection, database, run) || step.call <= (scanCalls.get(key) ?? 0)) {
    return;
  }
  scanCalls.set(key, step.call);
  changeIsland(connection, (island) => {
    const now = island.redis.scans[String(database)];
    return now === undefined ? island : withScan(island, database, scanningAfter(now, step));
  });
}

/**
 * Has the core make the calls of a scan one after the other, from the cursor kept, until its run ends, it is cancelled
 * or a newer run starts; the island keeps each page as it comes.
 */
async function continueScan(connection: ConnectionId, database: number, run: number): Promise<void> {
  const state = treeOf(connection).island.redis.scans[String(database)];
  if (state === undefined || state.scan.ended !== undefined || !isRunning(connection, database, run)) {
    return;
  }
  scanCalls.set(`${connection} ${String(database)}`, 0);
  const read = scanRead(connection, database);
  hear(read, (step) => {
    applyScanStep(connection, database, run, step as ScanStep);
  });
  const args = { connection, database, cursor: state.scan.cursor, returned: state.scan.returned, scanRun: run };
  const result = await startRead('tree.scan-namespaces', connection, args, read);
  if (!isRunning(connection, database, run)) {
    return;
  }
  if (result.kind === 'read') {
    if (result.result !== null && typeof result.result === 'object') {
      applyScanStep(connection, database, run, result.result as ScanStep);
    }
    return;
  }
  changeIsland(connection, (island) => {
    const now = island.redis.scans[String(database)];
    return now === undefined ? island : withScan(island, database, scanStopped(now, messageOf(result)));
  });
}

/** **Load more**: scans a database further, from the cursor kept, for 10,000 more keys. */
export function loadMoreKeys(connection: ConnectionId, database: number): void {
  const run = nextRun(connection, database);
  changeIsland(connection, (island) =>
    withScan(island, database, loadingMore(island.redis.scans[String(database)], Date.now())),
  );
  void continueScan(connection, database, run);
}

/** What a call of a refresh sends (`next` of `core/features/src/tree/refresh.rs`). */
type RefreshStep =
  | {
      readonly step: 'reads';
      readonly call: number;
      readonly refreshRun?: number;
      readonly results: readonly RefreshedRead[];
    }
  | {
      readonly step: 'counts';
      readonly call: number;
      readonly refreshRun?: number;
      readonly counts: Readonly<Record<string, Readonly<Record<string, number>>>>;
    };

/** The identifier of a refresh of a connection, or of one of its databases. */
function refreshRead(connection: ConnectionId, scope: RefreshScope): string {
  return scope.kind === 'connection'
    ? `tree:${connection}:refresh`
    : `tree:${connection}:refresh:${String(scope.database)}`;
}

/** The run of each refresh, by its identifier: a newer refresh of the same scope stops an older one. */
const refreshRuns = new Map<string, number>();

/** The scans a refresh read the first page of go on, call after call. */
function continueScans(
  connection: ConnectionId,
  results: readonly RefreshedRead[],
  runs: ReadonlyMap<number, number>,
): void {
  for (const { read, result } of results) {
    const database = (read.args as Readonly<Record<string, Json>>)['database'];
    if (result.kind === 'loaded' && read.read === 'tree.scan-namespaces' && typeof database === 'number') {
      void continueScan(connection, database, runs.get(database) ?? 0);
    }
  }
}

/** The counts of the collections a refresh listed, by database: a count that failed shows nothing. */
function keepCounts(connection: ConnectionId, counts: Extract<RefreshStep, { step: 'counts' }>['counts']): void {
  changeIsland(connection, (island) => ({
    ...island,
    mongodb: {
      ...island.mongodb,
      counts: Object.entries(counts).reduce(
        (kept, [database, arrived]) => withCounts(kept, database, arrived),
        island.mongodb.counts,
      ),
    },
  }));
}

/** Whether a refresh also reads a database that is collapsed: the filter needs its collections. */
export type Collapsed = 'skip-collapsed' | 'read-even-collapsed';

/**
 * `tree.refresh`: reads again the whole connection or one database, as the island is now; while it reads, what was
 * shown stays. A connection that is not connected is connected first, which reads the tree anew.
 */
export async function refreshTree(
  state: AppState,
  connection: ConnectionId,
  scope: RefreshScope,
  collapsed: Collapsed = 'skip-collapsed',
): Promise<void> {
  const island = treeOf(connection).island;
  const seen =
    collapsed === 'read-even-collapsed' && scope.kind === 'database'
      ? { ...island, expanded: [...island.expanded, nodeId({ kind: 'database', database: scope.database })] }
      : island;
  const args = refreshArgs(state, seen, connection, scope);
  const reads = refreshReads(args);
  if (reads.length === 0) {
    return;
  }
  const runs = new Map(
    reads.flatMap((read) => {
      const database = (read.args as Readonly<Record<string, Json>>)['database'];
      return read.read === 'tree.scan-namespaces' && typeof database === 'number'
        ? [[database, nextRun(connection, database)] as const]
        : [];
    }),
  );
  changeIsland(connection, (before) => whileRefreshing(before, reads, Date.now()));
  const read = refreshRead(connection, scope);
  const refreshRun = (refreshRuns.get(read) ?? 0) + 1;
  refreshRuns.set(read, refreshRun);
  const applied = { reads: false, counts: false };
  // The refresh is over for the island once its reads are shown: the counts that follow are not waited for.
  let shown: () => void = () => undefined;
  const listed = new Promise<void>((resolve) => {
    shown = resolve;
  });
  const apply = (step: RefreshStep): void => {
    if (step.refreshRun !== refreshRun || refreshRuns.get(read) !== refreshRun || applied[step.step]) {
      return;
    }
    applied[step.step] = true;
    if (step.step === 'counts') {
      keepCounts(connection, step.counts);
      return;
    }
    changeIsland(connection, (before) => refreshed(before, step.results));
    continueScans(connection, step.results, runs);
    shown();
  };
  hear(read, (step) => {
    apply(step as RefreshStep);
  });
  const ended = (async (): Promise<void> => {
    const result = await startRead('tree.refresh', connection, { ...(args as object), refreshRun }, read);
    if (refreshRuns.get(read) !== refreshRun) {
      return;
    }
    if (result.kind === 'read' && result.result !== null && typeof result.result === 'object') {
      apply(result.result as RefreshStep);
      return;
    }
    if (!applied.reads) {
      changeIsland(connection, (before) => notRefreshed(before, reads, messageOf(result)));
    }
  })();
  await Promise.race([listed, ended]);
}

const listing = new Set<ConnectionId>();

/** Lists the collections of every database the filter needs, one database after the other (`tree.filter`). */
export async function listForFilter(state: AppState, connection: ConnectionId): Promise<void> {
  if (listing.has(connection)) {
    return;
  }
  listing.add(connection);
  const tried = new Set<string>();
  try {
    for (;;) {
      const saved = savedConnection(state.connections, connection);
      const database = databasesToList(treeOf(connection).island, saved).find((each) => !tried.has(each));
      if (database === undefined) {
        return;
      }
      tried.add(database);
      await refreshTree(state, connection, { kind: 'database', database }, 'read-even-collapsed');
    }
  } finally {
    listing.delete(connection);
  }
}
