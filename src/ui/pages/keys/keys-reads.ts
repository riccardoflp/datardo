/**
 * The reads of a keys tab, started through the bridge as Read features the runner carries out: the scan, which the
 * core carries call after call and whose steps come as they are read (`key.scan`, D84), **Scan more**, a new pattern or
 * type, a refresh (`key.refresh` asks it), the expiry and the size of the rows on screen (`key.details`) and the key
 * the inspector island shows (`key.inspect:read`). The window keeps what they give; a newer scan stops an older one.
 */
import { detailsArgs, type DetailsRead } from '../../../features/key/details';
import { type InspectedKey } from '../../../features/key/inspect';
import { pattern } from '../../../features/key/pattern';
import type { ScanRow, ScanState } from '../../../features/key/scan';
import { selectionAfter, selectionFound } from '../../../features/key/select';
import { scanArgsOf, type ReadDetails } from '../../../features/key/show';
import { bytesOfHex, hexOf, typeFilterOf, type KeyName } from '../../../features/key/types';
import type { Intent, IntentResult, ReadDelta } from '../../../shared/bridge';
import type { Json } from '../../../shared/engine-request';
import { featureId } from '../../../shared/ids';
import { changeTab, keysTabOf, type KeysTab } from './keys-store';
import { pageStateOf } from './keys-state';

async function read(state: KeysTab, feature: string, args: Json, more: Partial<Intent> = {}): Promise<IntentResult> {
  return window.datardo.start({
    feature: featureId(feature),
    target: { kind: 'redis-database', connection: state.where.connection, database: state.where.database },
    place: 'toolbar',
    args,
    ...more,
  });
}

function messageOf(result: IntentResult): string | undefined {
  return result.kind === 'failed' || result.kind === 'refused' ? result.message : undefined;
}

/** What `key.details` read before a new scan: still shown, read again once on screen. */
function staleDetails(details: ReadonlyMap<string, ReadDetails>): ReadonlyMap<string, ReadDetails> {
  return new Map([...details].map(([key, read]) => [key, { ...read, stale: true }]));
}

/** The tab once a run ends: the selection and the details keep the keys the scan found. */
function afterRun(state: KeysTab): KeysTab {
  const rows = state.scan?.rows ?? [];
  const found = new Set(rows.map((row) => hexOf(row.name)));
  return {
    ...state,
    selection: selectionFound(
      state.selection,
      rows.map((row) => row.name),
    ),
    details: new Map([...state.details].filter(([key]) => found.has(key))),
  };
}

/** What a step of the scan sends (`ScanDelta` of `core/features/src/key/scan.rs`): the rows it adds and where it is. */
interface ScanDelta {
  readonly rows: readonly ScanRow[];
  readonly cursor: string;
  readonly total?: number;
  readonly calls: number;
  readonly run: ScanState['run'];
  readonly ended?: ScanState['ended'];
  /** The scan of the tab it belongs to, as {@link scanAgain} numbered it. */
  readonly tabRun?: number;
}

/** The identifier of a tab's scan: it starts with the tab's, so that the core drops it when the tab closes. */
function scanRead(tab: string): string {
  return `${tab}:scan`;
}

/**
 * Adds a step of the scan to the tab: its rows after those found, and where the scan is. A step of an older scan, or
 * one the tab has already (the last also ends the read), is left; one that comes after **Cancel** keeps the run ended.
 */
function applyStep(tab: string, delta: ScanDelta): void {
  changeTab(tab, (now) => {
    if (delta.tabRun !== now.scanRun || delta.calls <= (now.scan?.calls ?? 0)) {
      return now;
    }
    const { previous: _previous, ...rest } = now;
    // The first step of a new scan takes the place of the scan before: what was read of each key is read again.
    const first = now.scan === undefined ? { details: staleDetails(now.details) } : {};
    const ended = now.scanning ? delta.ended : (delta.ended ?? now.scan?.ended ?? 'stopped');
    const total = delta.total ?? now.scan?.total;
    const scan: ScanState = {
      rows: [...(now.scan?.rows ?? []), ...delta.rows],
      cursor: delta.cursor,
      calls: delta.calls,
      run: delta.run,
      ...(total === undefined ? {} : { total }),
      ...(ended === undefined ? {} : { ended }),
    };
    const next = { ...rest, ...first, scan, scanning: now.scanning && ended === undefined };
    return ended === undefined ? next : afterRun(next);
  });
}

let hearing = false;

/** Hears the steps of the scans, once: each goes to the tab whose scan it is. */
function hearSteps(): void {
  if (hearing) {
    return;
  }
  hearing = true;
  window.datardo.onRead((delta: ReadDelta) => {
    if (delta.read.endsWith(':scan') && delta.result !== null && typeof delta.result === 'object') {
      applyStep(delta.read.slice(0, -':scan'.length), delta.result as ScanDelta);
    }
  });
}

/** Starts the scan's read in the core, or resumes it, and follows how it ends. */
async function continueScan(tab: string, run: number, resume: boolean): Promise<void> {
  const state = keysTabOf(tab);
  if (state?.run !== run || !state.scanning) {
    return;
  }
  hearSteps();
  const args = resume ? { tabRun: state.scanRun } : { ...(scanArgsOf(pageStateOf(state), '0') as object), tabRun: run };
  const result = await read(state, 'key.scan', args, { read: scanRead(tab), ...(resume ? { resume } : {}) });
  if (keysTabOf(tab)?.run !== run) {
    return;
  }
  if (result.kind === 'read') {
    if (result.result !== null && typeof result.result === 'object') {
      applyStep(tab, result.result as ScanDelta);
    }
    return;
  }
  const error = messageOf(result);
  const unsupported = result.kind === 'refused' && result.code === 'key.scan/unsupported';
  changeTab(tab, (now) => {
    const { previous: _previous, ...rest } = now;
    return {
      ...rest,
      scanning: false,
      ...(error === undefined || unsupported ? {} : { error }),
      ...(unsupported ? { last: { ...now.last, type: 'all' as const } } : {}),
    };
  });
}

/**
 * Starts a scan from cursor 0 with what the tab asks now. The rows of the scan before stay drawn until the first page
 * comes; the selection keeps the keys the first run finds; the key of the inspector island is read again.
 */
export function scanAgain(tab: string, change: (state: KeysTab) => KeysTab = (state) => state): void {
  let run = 0;
  changeTab(tab, (before) => {
    const asked = change(before);
    run = before.run + 1;
    const { scan, error: _error, previous: _previous, inspected, ...rest } = asked;
    const previous = scan === undefined ? before.previous : { scan, last: before.last };
    return {
      ...rest,
      run,
      scanRun: run,
      scanning: true,
      ...(previous === undefined ? {} : { previous }),
      ...(inspected === undefined ? {} : { inspected: { ...inspected, stale: true } }),
    };
  });
  void continueScan(tab, run, false);
}

/** `Enter` in the pattern field: what is typed becomes the pattern (`key.pattern`), and a new scan starts. */
export function scanTyped(tab: string): void {
  scanAgain(tab, (state) => ({
    ...state,
    last: { typed: state.field, pattern: pattern({ kind: 'typed', text: state.field }), type: state.last.type },
  }));
}

/** The type filter changes: a new scan from cursor 0 with `TYPE <type>`. */
export function scanType(tab: string, type: string): void {
  scanAgain(tab, (state) => ({ ...state, last: { ...state.last, type: typeFilterOf(type) } }));
}

/** **Scan more**: the core goes on from where the last run stopped; the rows and the selection are kept. */
export function scanMore(tab: string): void {
  let run = 0;
  changeTab(tab, (state) => {
    run = state.run + 1;
    if (state.scan === undefined) {
      return state;
    }
    const { ended: _ended, ...scan } = state.scan;
    return { ...state, run, scanning: true, scan: { ...scan, run: { calls: 0, found: 0 } } };
  });
  void continueScan(tab, run, true);
}

/** **Cancel**: the core stops the scan after the call in flight; the keys found and the cursor are kept. */
export function stopScan(tab: string): void {
  void window.datardo.stopRead(scanRead(tab), false);
  changeTab(tab, (state) => {
    const { previous: _previous, ...rest } = state;
    const stopped = { ...rest, run: state.run + 1, scanning: false };
    return state.scan === undefined
      ? stopped
      : afterRun({ ...stopped, scan: { ...state.scan, ended: state.scan.ended ?? 'stopped' } });
  });
}

/** What `key.details` read, as the tab keeps it: the date of expiry from the time of the read. */
function keptDetails(result: DetailsRead, readAt: number): ReadonlyMap<string, ReadDetails> {
  return new Map(
    result.keys.map((key) => [
      hexOf(key.name),
      key.gone
        ? { expiresAt: null, gone: true }
        : {
            expiresAt: key.timeLeft === undefined || key.timeLeft === null ? null : readAt + key.timeLeft,
            ...(key.size === undefined ? {} : { size: key.size }),
          },
    ]),
  );
}

/** Reads the expiry and the size of keys not read yet, in one pipeline; a row found gone leaves the selection. */
export async function readDetails(tab: string, names: readonly KeyName[]): Promise<void> {
  const state = keysTabOf(tab);
  if (state === undefined || names.length === 0) {
    return;
  }
  const sizes = state.sizesRefused ? 'skip' : 'read';
  const args = detailsArgs(state.where.connection, state.where.database, names, sizes);
  const result = await read(state, 'key.details', args);
  if (result.kind !== 'read') {
    return;
  }
  const details = result.result as DetailsRead;
  const kept = keptDetails(details, Date.now());
  changeTab(tab, (now) => {
    let selection = now.selection;
    for (const key of details.keys.filter((each) => each.gone)) {
      selection = selectionAfter(selection, { kind: 'gone', key: key.name }, []);
    }
    return {
      ...now,
      details: new Map([...now.details, ...kept]),
      sizesRefused: now.sizesRefused || details.sizes === 'refused',
      selection,
    };
  });
}

/**
 * Reads what the inspector island shows of the one key selected: `TYPE`, `PTTL`, `MEMORY USAGE`, `OBJECT ENCODING`.
 * What it showed stays until the read comes; a read of a key no longer selected is left.
 */
export async function readInspected(tab: string, keyHex: string): Promise<void> {
  const state = keysTabOf(tab);
  const name = bytesOfHex(keyHex);
  if (state === undefined || name === undefined) {
    return;
  }
  const result = await read(state, 'key.inspect:read', {
    connection: state.where.connection,
    database: state.where.database,
    key: keyHex,
  });
  const readAt = Date.now();
  changeTab(tab, (now) => {
    if (!now.selection.keys.has(keyHex)) {
      return now;
    }
    const key = result.kind === 'read' ? (result.result as InspectedKey | 'gone') : undefined;
    const inspected =
      key === undefined
        ? { kind: 'failed' as const, error: messageOf(result) ?? '' }
        : key === 'gone'
          ? { kind: 'gone' as const }
          : { kind: 'loaded' as const, key, readAt };
    return { ...now, inspected: { key: keyHex, read: inspected } };
  });
}
