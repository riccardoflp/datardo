/**
 * The pages of a list, a sorted set and a stream in a key tab (`value.read-list`, `value.read-sorted-set`,
 * `value.read-stream`), which the core reads as continuing reads (D84): the first page with the end, order and range
 * the toolbar set, **Load more**, which the core goes on with from where it paused, and the reads the toolbar starts
 * (**From the head**, **From the tail**, **Go to index**, **Lowest first**, **Highest first**, **Min score**, **Max
 * score**, **Newest first**, **Oldest first**, **From**, **To**). Each page comes as the core reads it, and the window
 * adds its rows. What a read refuses is said under the toolbar, and the rows read stay. A sorted set whose server
 * refuses `REV` or `BYSCORE` is read again by the core with the older commands; its page says so, and the tab's later
 * reads are started so.
 */
import type { StreamEntry } from '../../../features/value/read-stream';
import { rowName, type ValueRow } from '../../../features/value/show';
import { fieldsOf, hexOf, isValueType, type ValueType } from '../../../features/value/types';
import type { ReadDelta } from '../../../shared/bridge';
import type { Json } from '../../../shared/engine-request';
import { featureId } from '../../../shared/ids';
import { failedRead, isCurrent, keyTarget } from './value-start';
import { changeValue, valueTabOf, type ValueTab } from './value-store';

/** The Read of each type read by pages, and the arguments of its first page by default. */
const orderedReads: Readonly<Partial<Record<ValueType, { readonly feature: string; readonly first: Json }>>> = {
  list: { feature: 'value.read-list', first: { form: 'full', from: 'head', index: '0' } },
  zset: { feature: 'value.read-sorted-set', first: { form: 'full', order: 'lowest', min: '', max: '' } },
  stream: { feature: 'value.read-stream', first: { form: 'full', order: 'newest', from: '', to: '' } },
};

/** Whether the tab's type is read by pages: a list, a sorted set, a stream. */
export function isReadByPages(type: string): boolean {
  return isValueType(type) && orderedReads[type] !== undefined;
}

/** The arguments of the first page of the tab's type: those the toolbar set, or the type's default. */
export function firstArgs(tab: ValueTab): Json {
  const reading = isValueType(tab.type) ? orderedReads[tab.type] : undefined;
  return { ...fieldsOf(reading?.first ?? null), ...fieldsOf(tab.first ?? null) } as Json;
}

/** One argument of the first page, as text: `from`, `order`, `min`… */
export function firstArg(tab: ValueTab, name: string): string {
  const value = fieldsOf(firstArgs(tab))[name];
  return typeof value === 'string' ? value : '';
}

/** Whether a sorted set is read in a range of scores: **Min score** or **Max score** was read with. */
export function isRanged(tab: ValueTab): boolean {
  return tab.type === 'zset' && (firstArg(tab, 'min').trim() !== '' || firstArg(tab, 'max').trim() !== '');
}

/**
 * What a call of the read sends (`PageDelta` of `core/features/src/value/pages.rs`): the page read, with the calls of
 * the read and the run of the tab it was started with.
 */
export interface PageDelta {
  /** The length read with the page. */
  readonly count: number;
  /** Whether **Load more** goes on. */
  readonly more: boolean;
  /** The calls of the read, this one with them: 1 for the first page of a start. */
  readonly calls: number;
  readonly tabRun?: number;
  /** A list's elements, each with its index from the head. */
  readonly elements?: readonly { readonly index: number; readonly element: Uint8Array }[];
  /** **Go to index** beyond the ends of a list: *No element at index 5000: the list has 1,204.* */
  readonly beyond?: string;
  /** A sorted set's members, with their scores, and their ranks without a range of scores. */
  readonly members?: readonly { readonly member: Uint8Array; readonly score: string; readonly rank?: number }[];
  /** How many members the range of scores holds (`ZCOUNT`). */
  readonly inRange?: number;
  /** The sorted set was read with the older commands, its server having refused `REV` or `BYSCORE`. */
  readonly older?: boolean;
  /** A stream's entries. */
  readonly entries?: readonly StreamEntry[];
}

/** The rows of a page: a list's elements, a sorted set's members, or a stream's entries. */
export function pageRows(page: PageDelta): readonly ValueRow[] {
  if (page.elements !== undefined) {
    return page.elements.map((each) => ({ cells: { Index: String(each.index), Element: each.element } }));
  }
  if (page.members !== undefined) {
    return page.members.map((each) => ({
      cells: { Rank: each.rank === undefined ? '' : String(each.rank), Member: each.member, Score: each.score },
    }));
  }
  return (page.entries ?? []).map((entry) => ({ cells: {}, entry }));
}

/** The identifier of a key tab's read of its value: one a tab, so that a newer read of the value stops the older. */
function valueRead(tab: string): string {
  return `${tab}:value`;
}

/**
 * What the window knows of a tab's read of pages: the run of the tab it was started with, the calls it has applied,
 * and the toolbar's arguments it reads, which are the tab's first page once the first page comes.
 */
interface Reading {
  readonly run: number;
  readonly calls: number;
  readonly asked?: Json;
}

const readings = new Map<string, Reading>();

/**
 * The tab with a page added: after the rows read (**Load more**), or in place of the rows of before (the first page
 * of a start); where the next starts, its notes, and the first row selected when asked. The first page of a read the
 * toolbar started makes its arguments those a refresh reads again, and drops a list's selection, whose indexes are
 * other elements once the list is read from elsewhere.
 */
function withPage(now: ValueTab, page: PageDelta, asked: Json | undefined): ValueTab {
  const { next: _next, beyond: _beyond, inRange: _inRange, problem: _problem, selectFirst, ...rest } = now;
  const starts = page.calls === 1;
  const before = starts ? [] : now.rows;
  const rows = pageRows(page);
  const first = rows[0];
  const selects = selectFirst === true && before.length === 0 && first !== undefined;
  const name = first === undefined ? '' : hexOf(rowName(first));
  const toolbar = starts && asked !== undefined;
  const dropped = toolbar && now.type === 'list';
  const reads = toolbar ? asked : now.first;
  // The core read the older way: the pages after this one, and those a refresh reads, are started so too.
  const firstArgs = page.older === true ? { ...fieldsOf(reads ?? null), older: true } : reads;
  return {
    ...rest,
    rows: [...before, ...rows],
    loadingMore: false,
    ...(firstArgs === undefined ? {} : { first: firstArgs }),
    ...(page.more ? { next: true as const } : {}),
    ...(page.beyond === undefined ? {} : { beyond: page.beyond }),
    ...(page.inRange === undefined ? {} : { inRange: page.inRange }),
    ...(dropped ? { selection: { keys: new Set<string>() } } : {}),
    ...(selects ? { selection: { keys: new Set([name]), anchor: name } } : {}),
  };
}

/** Adds a page to the tab, unless it is of an older run of the tab or one already added (the last also ends the read). */
function applyStep(tab: string, page: PageDelta): void {
  const reading = readings.get(tab);
  if (reading === undefined || page.tabRun !== reading.run || page.calls <= reading.calls) {
    return;
  }
  readings.set(tab, { run: reading.run, calls: page.calls });
  changeValue(tab, (now) => (now.run === reading.run ? withPage(now, page, reading.asked) : now));
}

let hearing = false;

/** Hears the pages the core reads, once: each goes to the key tab whose read it is, while the tab reads by pages. */
function hearSteps(): void {
  if (hearing) {
    return;
  }
  hearing = true;
  window.datardo.onRead((delta: ReadDelta) => {
    if (!delta.read.endsWith(':value') || delta.result === null || typeof delta.result !== 'object') {
      return;
    }
    const tab = delta.read.slice(0, -':value'.length);
    if (isReadByPages(valueTabOf(tab)?.type ?? '')) {
      applyStep(tab, delta.result as PageDelta);
    }
  });
}

/** How a read of pages starts: with the arguments asked (by the toolbar, or those of the first page), or resumed. */
type Start = { readonly asked: Json; readonly toolbar: boolean } | 'resume';

/**
 * Starts the read of the pages in the core, or resumes it (**Load more**), and follows how it ends; what is refused is
 * said under the toolbar and the rows stay.
 */
async function readPages(tab: string, run: number, start: Start): Promise<void> {
  const state = valueTabOf(tab);
  const reading = state !== undefined && isValueType(state.type) ? orderedReads[state.type] : undefined;
  if (state === undefined || reading === undefined) {
    return;
  }
  hearSteps();
  const resume = start === 'resume';
  const kept = readings.get(tab);
  readings.set(tab, {
    run,
    calls: resume && kept?.run === run ? kept.calls : 0,
    ...(start !== 'resume' && start.toolbar ? { asked: start.asked } : {}),
  });
  const result = await window.datardo.start({
    feature: featureId(reading.feature),
    target: keyTarget(state.where),
    place: 'toolbar',
    args: start === 'resume' ? { tabRun: run } : { ...fieldsOf(start.asked), tabRun: run },
    read: valueRead(tab),
    ...(resume ? { resume } : {}),
  });
  if (!isCurrent(tab, run)) {
    return;
  }
  if (result.kind === 'read' && result.result !== null && typeof result.result === 'object') {
    applyStep(tab, result.result as PageDelta);
  } else if (result.kind === 'refused') {
    changeValue(tab, (now) => (now.run === run ? { ...now, problem: result.message, loadingMore: false } : now));
  } else if (result.kind === 'failed') {
    failedRead(tab, run, result);
  } else {
    changeValue(tab, (now) => (now.run === run ? { ...now, loadingMore: false } : now));
  }
}

/** **Load more**: the core goes on with the next page of a list, a sorted set or a stream, and its rows are added. */
export async function readOrdered(tab: string, run: number): Promise<void> {
  await readPages(tab, run, 'resume');
}

/** Reads the first page of a list, a sorted set or a stream again, whose rows then replace those shown. */
export async function readFirstOrdered(tab: string, run: number, asked: Json): Promise<void> {
  await readPages(tab, run, { asked, toolbar: false });
}

/**
 * A read the toolbar starts: the first page again with the arguments changed (`{ from: 'tail' }`, `{ min, max }`…),
 * which a refresh then reads again. The rows read until then stay while it is refused.
 */
export async function readFromToolbar(tab: string, change: Readonly<Record<string, Json>>): Promise<void> {
  const state = valueTabOf(tab);
  if (state === undefined || !isReadByPages(state.type)) {
    return;
  }
  const asked = { ...fieldsOf(firstArgs(state)), ...change } as Json;
  const run = state.run + 1;
  changeValue(tab, (now) => ({ ...now, run, loadingMore: true }));
  await readPages(tab, run, { asked, toolbar: true });
}
