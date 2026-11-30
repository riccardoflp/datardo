/**
 * The reads of a collection tab, started through the bridge and kept in the window's memory of the tab: the page of
 * documents (`query.run`, and `table.refresh` which reads the query last run again), its count (`query.count`) and the
 * fields of its sample (`query.field-hints`). The page is a read the core carries call after call under the tab's
 * `run` (D84): the `find` of the page, its count when asked, and the last page that has documents when the page asked
 * for is past the end; each step comes as it is read, and the window keeps it. A newer run stops the older, whose
 * steps are never shown; **Cancel** stops it. A count asked for with a click is a read of its own.
 */
import type { Count, CountedKind } from '../../features/query/count';
import type { FieldHint } from '../../features/query/field-hints';
import { keptQuery, keptText } from '../../features/query/restore';
import { cancelledLine, checkedQuery, failureLine, type RunResult } from '../../features/query/run';
import { optionFields, type ErrorLine, type PageSize, type QueryTexts } from '../../features/query/types';
import { findOfTexts, queryJson } from '../../features/saved-query/types';
import { countAgain } from '../../features/table/paging';
import { selectionAfter } from '../../features/table/selection';
import { setting } from '../../features/settings/read';
import type { IntentResult, ReadDelta } from '../../shared/bridge';
import type { Json } from '../../shared/engine-request';
import { featureId, type ConnectionId, type TabId } from '../../shared/ids';
import { recordRecent } from '../pages/saved-query/queries-store';
import { currentAppState } from '../state/store';
import { changeCollection, collectionOf, shownBefore, textsRan, type CollectionTab } from './collection-store';

/** The collection a tab shows, and the tab. */
export interface CollectionRef {
  readonly tab: TabId;
  readonly connection: ConnectionId;
  readonly database: string;
  readonly collection: string;
  /** A collection keeps a count of itself; a view and a time series collection do not. */
  readonly kind: CountedKind;
}

/** How a query is run: from the bar, again as last run (paging, refresh), with a page and a page size. */
export interface RunHow {
  readonly texts: 'bar' | 'ran';
  readonly page?: number;
  readonly pageSize?: PageSize;
  /** A refresh keeps the selection of the documents still in the page and counts again. */
  readonly refresh?: boolean;
  /** Counts again; a page turn does not. */
  readonly count: boolean;
}

/** The run of each tab: a newer run makes an older one's result be dropped. */
const runs = new Map<TabId, number>();

/** What a call of a tab's run sends (`next` of `core/features/src/query/run.rs`). */
type RunStep =
  | (RunResult & { readonly step: 'page'; readonly call: number; readonly page: number; readonly tabRun?: number })
  | { readonly step: 'count'; readonly call: number; readonly counted: Count; readonly tabRun?: number };

/** What the run of a tab in progress has applied of its steps: the last page's call, and whether it was counted. */
interface RunApplied {
  readonly ref: CollectionRef;
  readonly run: number;
  readonly how: RunHow;
  readonly sent: number;
  page: number;
  counted: boolean;
}

/** The run in progress of each tab. */
const applied = new Map<TabId, RunApplied>();
/** The collection each open collection tab shows, for what starts a read without its page (the status line). */
const refs = new Map<TabId, CollectionRef>();

/**
 * What a tab in Aggregate does in place of its query: it runs its pipeline (`aggregate.run`) for the run button, the
 * paging and **Refresh**; a header click sorts the output (`aggregate.sort-column`); the headers show the directions of
 * that sort. The aggregate area of the window registers them, so that the query and the table need not import it.
 */
export interface PipelineHooks {
  readonly run: (ref: CollectionRef, how: RunHow) => Promise<void>;
  readonly sort: (ref: CollectionRef, key: string) => void;
  readonly directions: (tab: TabId) => ReadonlyMap<string, 1 | -1>;
}

let pipelineHooks: PipelineHooks | undefined;

/** Registers what a tab in Aggregate does in place of its query. */
export function setPipelineHooks(hooks: PipelineHooks): void {
  pipelineHooks = hooks;
}

/** What a tab in Aggregate does in place of its query, once the aggregate area of the window is loaded. */
export function pipelineHooksOf(): PipelineHooks | undefined {
  return pipelineHooks;
}

/** Remembers the collection a tab shows. */
export function registerCollection(ref: CollectionRef): void {
  refs.set(ref.tab, ref);
}

/** The collection a tab shows, once its page was drawn. */
export function collectionRefOf(tab: TabId): CollectionRef | undefined {
  return refs.get(tab);
}

/** Where a read of the tab is started from, and the identifier of a read the core carries call after call. */
interface StartedAs {
  readonly place?: 'query-bar' | 'paging' | 'status-line';
  readonly read?: string;
}

function start(ref: CollectionRef, feature: string, args: Json, as: StartedAs = {}): Promise<IntentResult> {
  return window.datardo.start({
    feature: featureId(feature),
    target: { kind: 'collection', connection: ref.connection, database: ref.database, collection: ref.collection },
    ...(as.place === undefined ? {} : { place: as.place }),
    args,
    ...(as.read === undefined ? {} : { read: as.read }),
  });
}

/** The identifier of a tab's run: it starts with the tab's, so that the core drops it when the tab closes. */
function runRead(tab: TabId): string {
  return `${tab}:run`;
}

function timeLimitMs(): number {
  return setting(currentAppState().settings, 'datardo.query.timeLimitSeconds') * 1000;
}

/** The query refused before anything is sent: the error line and the fields outlined. */
function refused(ref: CollectionRef, texts: QueryTexts, now: number): boolean {
  const checked = checkedQuery(texts, now);
  if (checked.ok) {
    return false;
  }
  changeCollection(ref.tab, (before) => ({
    ...before,
    query: {
      ...before.query,
      invalid: checked.invalid,
      // A field of the options at fault opens their row, so that its outline is seen (`query.find-options`).
      optionsOpen: before.query.optionsOpen || checked.invalid.some((field) => optionFields.includes(field)),
      error: { message: checked.message, runAgain: false },
    },
  }));
  return true;
}

/** **Cancel**: stops the query of a tab that is running, in the call it is at. */
export function cancelQuery(tab: TabId): void {
  void window.datardo.stopRead(runRead(tab), false);
}

function errorAfter(result: IntentResult, failure: string | undefined): ErrorLine | undefined {
  if (failure !== undefined) {
    return failureLine({ message: failure }, timeLimitMs());
  }
  switch (result.kind) {
    case 'cancelled':
      return cancelledLine;
    case 'refused':
      return { message: result.message, runAgain: false };
    case 'failed':
      return {
        message: result.message,
        ...(result.details === undefined ? {} : { details: result.details }),
        runAgain: true,
      };
    case 'read':
    case 'done':
      return undefined;
  }
}

function isNotConnected(message: string): boolean {
  return /not connected|no client|connect first/i.test(message);
}

/** The tab after the read of a page: its documents, or the error line with the rows shown before kept. */
function afterRead(before: CollectionTab, result: IntentResult, milliseconds: number, refresh: boolean): CollectionTab {
  const read = result.kind === 'read' ? (result.result as RunResult) : undefined;
  const error = errorAfter(result, read?.failure);
  const base = { ...before, running: false };
  if (read === undefined || read.failure !== undefined) {
    const { error: _gone, ...query } = before.query;
    const notConnected = error !== undefined && isNotConnected(error.message);
    const phase =
      result.kind === 'cancelled' && before.hasRows
        ? { kind: 'shown' as const }
        : { kind: 'failed' as const, notConnected };
    return { ...base, phase, query: error === undefined ? query : { ...query, error } };
  }
  const { error: _cleared, ...query } = before.query;
  const selection = refresh ? selectionAfter(query.selection, { kind: 'refresh' }, read.documents) : query.selection;
  return {
    ...base,
    documents: read.documents,
    hasRows: read.documents.length > 0,
    phase: { kind: 'shown' },
    milliseconds,
    query: { ...query, selection },
  };
}

function runArgs(ref: CollectionRef, collection: CollectionTab, how: RunHow, run: number): Json {
  const { query, count } = collection;
  // Without a count, the total already known says whether the page is past the end of the result.
  const total = !how.count && count.kind === 'counted' ? { total: count.count } : {};
  return {
    connection: ref.connection,
    database: ref.database,
    collection: ref.collection,
    texts: { ...textsRan(collection) },
    page: query.page,
    pageSize: query.pageSize,
    at: collection.ranAt,
    tab: ref.tab,
    keep: keptText(keptQuery(query)),
    kind: ref.kind,
    count: how.count,
    tabRun: run,
    ...total,
  };
}

/**
 * The tab as the run begins: the query that runs, its page, the error line emptied, the rows dimmed. What was shown
 * stays until the answer comes: the rows, the message of an empty result, the total counted before.
 */
function beginning(before: CollectionTab, how: RunHow, texts: QueryTexts, now: number): CollectionTab {
  const checked = checkedQuery(texts, now);
  const skip = checked.ok ? checked.query.skip : 0;
  const limit = checked.ok ? checked.query.limit : undefined;
  const sameSelection = how.refresh === true || how.texts === 'ran';
  const query = {
    ...before.query,
    ran: texts,
    page: how.page ?? before.query.page,
    pageSize: how.pageSize ?? before.query.pageSize,
    invalid: [],
    selection: sameSelection && how.page === undefined ? before.query.selection : { keys: [] },
  };
  return {
    ...before,
    started: true,
    query,
    phase: shownBefore(before) ? { kind: 'running' } : { kind: 'loading' },
    ranAt: how.texts === 'bar' || how.refresh === true ? now : before.ranAt,
    ranSkip: skip,
    ...(limit === undefined ? { ranLimit: undefined } : { ranLimit: limit }),
    running: true,
    ...(how.count ? { count: countAgain(before.count) } : {}),
  } as CollectionTab;
}

/**
 * `query.run`: runs the query of a tab, from the bar or as last run, for a page; or refuses it on the error line. The
 * count follows when asked; a newer run of the tab cancels this one and its result is dropped.
 */
export async function runQuery(ref: CollectionRef, how: RunHow): Promise<void> {
  const now = Date.now();
  const before = collectionOf(ref.tab);
  if (before.query.mode === 'aggregate' && pipelineHooks !== undefined) {
    await pipelineHooks.run(ref, how);
    return;
  }
  const texts = how.texts === 'bar' ? before.query.texts : textsRan(before);
  if (refused(ref, texts, now)) {
    return;
  }
  // A newer run with the tab's identifier stops the older one in the core.
  const run = (runs.get(ref.tab) ?? 0) + 1;
  runs.set(ref.tab, run);
  changeCollection(ref.tab, (tab) => beginning(tab, how, texts, now));
  const progress: RunApplied = { ref, run, how, sent: Date.now(), page: 0, counted: false };
  applied.set(ref.tab, progress);
  hearSteps();
  const feature = how.refresh === true ? 'table.refresh' : 'query.run';
  const args = runArgs(ref, collectionOf(ref.tab), how, run);
  const result = await start(ref, feature, args, { read: runRead(ref.tab) });
  if (runs.get(ref.tab) !== run) {
    return;
  }
  if (result.kind === 'read' && result.result !== null && typeof result.result === 'object') {
    applyStep(ref.tab, result.result as RunStep);
    return;
  }
  if (progress.page === 0) {
    changeCollection(ref.tab, (tab) => afterRead(tab, result, Date.now() - progress.sent, how.refresh === true));
  }
  // A run that ended before its count (it failed, it was cancelled) shows the total as `?`.
  if (how.count && !progress.counted) {
    changeCollection(ref.tab, (tab) => ({ ...tab, count: { kind: 'failed' } }));
  }
}

/** Keeps a step of a tab's run: one of an older run, or one already kept (the last also ends the read), is left. */
function applyStep(tab: TabId, step: RunStep): void {
  const progress = applied.get(tab);
  if (progress === undefined || step.tabRun !== progress.run) {
    return;
  }
  if (step.step === 'count') {
    if (!progress.counted) {
      progress.counted = true;
      keepCount(tab, step.counted);
    }
    return;
  }
  if (step.call <= progress.page) {
    return;
  }
  const first = progress.page === 0;
  progress.page = step.call;
  const read: IntentResult = { kind: 'read', result: step as unknown as Json };
  const milliseconds = Date.now() - progress.sent;
  if (step.call > 1) {
    // The last page that has documents, read because the page asked for is past the end: as a turn to that page.
    changeCollection(tab, (before) =>
      afterRead(
        { ...before, query: { ...before.query, page: step.page, selection: { keys: [] } } },
        read,
        milliseconds,
        false,
      ),
    );
  } else {
    changeCollection(tab, (before) => afterRead(before, read, milliseconds, progress.how.refresh === true));
  }
  if (!first) {
    return;
  }
  if (step.failure !== undefined) {
    // The core counts only a page read without a failure: the total shows `?`.
    if (progress.how.count) {
      changeCollection(tab, (before) => ({ ...before, count: { kind: 'failed' } }));
    }
    return;
  }
  if (progress.how.texts === 'bar') {
    // A find that ran without an error is added to the recent queries of its collection (`saved-query.recent`).
    recordRecent(progress.ref, queryJson(findOfTexts(textsRan(collectionOf(tab)))));
  }
}

/** The total a tab's run counted, or `?` when the count failed. */
function keepCount(tab: TabId, counted: Count): void {
  changeCollection(tab, (before) => ({
    ...before,
    count:
      'failure' in counted
        ? { kind: 'failed' }
        : { kind: 'counted', count: counted.count, estimated: counted.estimated },
  }));
}

const suffix = ':run';
let hearing = false;

/** Hears the steps of the runs, once: each goes to the tab whose run it is. */
function hearSteps(): void {
  if (hearing) {
    return;
  }
  hearing = true;
  window.datardo.onRead((delta: ReadDelta) => {
    if (delta.read.endsWith(suffix) && delta.result !== null && typeof delta.result === 'object') {
      applyStep(delta.read.slice(0, -suffix.length) as TabId, delta.result as RunStep);
    }
  });
}

/**
 * `query.count` with a click on an estimate or on `?`: the exact total of the filter last run; a count that fails
 * shows `?` and says why on the error line. (The count beside a query comes with its run.)
 */
async function countExactly(ref: CollectionRef, place: 'status-line' | 'paging'): Promise<void> {
  const tab = collectionOf(ref.tab);
  const run = runs.get(ref.tab);
  const args = {
    connection: ref.connection,
    database: ref.database,
    collection: ref.collection,
    filter: textsRan(tab).filter,
    at: tab.ranAt,
    kind: ref.kind,
    exact: true,
  };
  changeCollection(ref.tab, (before) => ({ ...before, count: countAgain(before.count) }));
  const result = await start(ref, 'query.count', args, { place });
  if (runs.get(ref.tab) !== run) {
    return;
  }
  const counted = result.kind === 'read' ? (result.result as Count) : undefined;
  if (counted !== undefined && !('failure' in counted)) {
    keepCount(ref.tab, counted);
    return;
  }
  const why = counted !== undefined && 'failure' in counted ? counted.failure : errorAfter(result, undefined)?.message;
  changeCollection(ref.tab, (before) => ({
    ...before,
    count: { kind: 'failed' },
    ...(why === undefined
      ? {}
      : { query: { ...before.query, error: { message: why, details: why, runAgain: false } } }),
  }));
}

/** A click on the total of a tab, on the status line or the paging row: counts it exactly. */
export function countTab(tab: TabId, place: 'status-line' | 'paging'): void {
  const ref = refs.get(tab);
  // In Aggregate, the count comes with each page of the pipeline's output (`aggregate.run`).
  if (ref !== undefined && collectionOf(tab).query.mode !== 'aggregate') {
    void countExactly(ref, place);
  }
}

/** `query.field-hints`: reads the sample of the collection once, and again after it was marked to read again. */
export async function readHints(ref: CollectionRef): Promise<void> {
  if (collectionOf(ref.tab).hints.kind !== 'unread') {
    return;
  }
  changeCollection(ref.tab, (before) => ({ ...before, hints: { kind: 'reading' } }));
  const result = await start(ref, 'query.field-hints', {
    connection: ref.connection,
    database: ref.database,
    collection: ref.collection,
  });
  const fields = result.kind === 'read' ? (result.result as readonly FieldHint[]) : [];
  changeCollection(ref.tab, (before) => ({ ...before, hints: { kind: 'read', fields } }));
}

/**
 * The names of the indexes of the collection, which **Hint** suggests: read once, the first time the row of
 * **Collation** and **Hint** is shown in the tab (`index.list`); a view has none of its own, and nothing is read.
 */
export async function readIndexNames(ref: CollectionRef): Promise<void> {
  if (ref.kind === 'view' || collectionOf(ref.tab).indexNames.kind !== 'unread') {
    return;
  }
  changeCollection(ref.tab, (before) => ({ ...before, indexNames: { kind: 'reading' } }));
  const result = await start(ref, 'index.list', {
    connection: ref.connection,
    database: ref.database,
    collection: ref.collection,
  });
  const list =
    result.kind === 'read' ? (result.result as { readonly indexes?: readonly { readonly name?: unknown }[] }) : {};
  const names = (list.indexes ?? []).flatMap((index) => (typeof index.name === 'string' ? [index.name] : []));
  changeCollection(ref.tab, (before) => ({ ...before, indexNames: { kind: 'read', names } }));
}
