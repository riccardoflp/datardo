/**
 * The reads of a key tab's value, started through the bridge as Read features the runner carries out (`value.show`):
 * `value.check`, then `value.count` and the first page of the type, at first and after every refresh of the
 * connection; **Load more**, **Load the whole value** and a filter typed in **Filter fields**. The window keeps what
 * they give; a newer read stops an older one.
 */
import { expiryCellText } from '../../../features/key/format-expiry';
import type { ValueCount } from '../../../features/value/count';
import { isWhole } from '../../../features/value/read-string';
import type { ValueRow } from '../../../features/value/show';
import { isValueType, type ValueType } from '../../../features/value/types';
import type { ReadDelta } from '../../../shared/bridge';
import type { Json } from '../../../shared/engine-request';
import { featureId } from '../../../shared/ids';
import { loadGroups } from './value-groups-reads';
import { hasMore } from './value-state';
import { firstArgs, readFirstOrdered, readOrdered } from './value-pages';
import { failedRead as failed, isCurrent, keyTarget, readValue as read } from './value-start';
import { changeValue, valueTabOf, type ValueTab } from './value-store';

export { keyTarget, messageOf } from './value-start';

/** A row of a hash as the core sends it (`HashRow` of `core/features/src/value/read_hash.rs`). */
export interface HashRow {
  readonly field: Uint8Array;
  readonly value: Uint8Array;
  /** Its milliseconds left, on Redis 7.4 or later; absent without an expiry of its own. */
  readonly left?: number;
}

/** A row of a set as the core sends it (`SetRow` of `core/features/src/value/read_set.rs`). */
export interface SetRow {
  readonly member: Uint8Array;
}

/** What a step of the scan of a hash or a set sends (`ScanDelta` of `core/features/src/value/read_hash.rs`). */
export interface ScanStep<T> {
  /** The rows this step found, after those before. */
  readonly rows: readonly T[];
  /** `whole`: the cursor came back 0; `paused`: **Load more** goes on; absent while the run goes on. */
  readonly ended?: 'whole' | 'paused';
  /** The calls of the whole scan: a step the tab has already is left. */
  readonly calls: number;
  /** The read of the tab it belongs to (`ValueTab.run`). */
  readonly tabRun?: number;
}

/** The identifier of a tab's value read: it starts with the tab's, so that the core drops it when the tab closes. */
function valueRead(tab: string): string {
  return `${tab}:value`;
}

/** The rows of a hash, each field's milliseconds left shown in the **Expiry** column. */
function hashRows(rows: readonly HashRow[], now: number): readonly ValueRow[] {
  return rows.map((row) => ({
    cells: {
      Field: row.field,
      Value: row.value,
      ...(row.left === undefined ? {} : { Expiry: expiryCellText(now + row.left, now) }),
    },
  }));
}

function setRows(rows: readonly SetRow[]): readonly ValueRow[] {
  return rows.map((row) => ({ cells: { Member: row.member } }));
}

/**
 * Adds a step of the scan of a hash or a set to the tab: its rows after those read. A step of an older read, or one
 * the tab has already (the last also ends the read), is left. The rows read before a refresh stay until the scan finds
 * a row or its run ends.
 */
function applyStep(tab: string, step: ScanStep<HashRow | SetRow>): void {
  changeValue(tab, (now) => {
    const scan = now.scan;
    if (step.tabRun !== now.run || scan === undefined || step.calls <= scan.calls) {
      return now;
    }
    const rows =
      now.type === 'hash'
        ? hashRows(step.rows as readonly HashRow[], Date.now())
        : setRows(step.rows as readonly SetRow[]);
    const before = scan.before === true;
    const waiting = before && rows.length === 0 && step.ended === undefined;
    const { moreBefore, ...rest } = now;
    return {
      ...rest,
      ...(waiting && moreBefore !== undefined ? { moreBefore } : {}),
      scan: {
        calls: step.calls,
        ...(step.ended === undefined ? {} : { ended: step.ended }),
        ...(waiting ? { before } : {}),
      },
      rows: waiting ? now.rows : before ? rows : [...now.rows, ...rows],
      loadingMore: step.ended === undefined,
      fieldExpiry: now.fieldExpiry || rows.some((row) => row.cells['Expiry'] !== undefined),
    };
  });
}

let hearing = false;

/** Hears the steps of the scans of hashes and sets, once: each goes to the tab whose value it is. */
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
    const type = valueTabOf(tab)?.type;
    if (type === 'hash' || type === 'set') {
      applyStep(tab, delta.result as ScanStep<HashRow | SetRow>);
    }
  });
}

/** Starts the scan of a hash or a set in the core, or resumes it (**Load more**), and follows how it ends. */
async function continueScan(tab: string, run: number, resume: boolean): Promise<void> {
  const state = valueTabOf(tab);
  if (state?.run !== run) {
    return;
  }
  hearSteps();
  const asked = { form: 'full', filter: state.filter, tabRun: run };
  const result = await window.datardo.start({
    feature: featureId(state.type === 'hash' ? 'value.read-hash' : 'value.read-set'),
    target: keyTarget(state.where),
    place: 'toolbar',
    args: resume ? asked : { ...asked, cursor: '0' },
    read: valueRead(tab),
    ...(resume ? { resume } : {}),
  });
  if (!isCurrent(tab, run)) {
    return;
  }
  if (result.kind !== 'read') {
    failed(tab, run, result);
    return;
  }
  if (result.result !== null && typeof result.result === 'object') {
    applyStep(tab, result.result as ScanStep<HashRow | SetRow>);
  }
}

/** What a part of a string sends (`StringDelta` of `core/features/src/value/read_string.rs`). */
interface StringDelta {
  readonly bytes: Uint8Array;
  /** Where the bytes start: where those loaded end, or 0 when the part starts the value. */
  readonly offset: number;
  readonly length: number;
  readonly calls: number;
  /** The length changed while the value was read: the part starts it again. */
  readonly changed: boolean;
  /** The read of the tab it belongs to: the tab's `run` when the read started. */
  readonly tabRun?: number;
}

/** The bytes of a part after those loaded. */
function joined(loaded: Uint8Array, part: Uint8Array): Uint8Array {
  const bytes = new Uint8Array(loaded.length + part.length);
  bytes.set(loaded);
  bytes.set(part, loaded.length);
  return bytes;
}

/**
 * Adds a part of the string to the tab: after the bytes loaded when it starts where they end, in their place when it
 * starts the value (the first part, or the first again after the length changed). A part of an older read of the tab,
 * or one the tab has already (the last also ends the read), is left.
 */
function addStringPart(tab: string, delta: StringDelta): void {
  changeValue(tab, (now) => {
    const loaded = now.string?.loaded;
    const starts = delta.changed || delta.offset === 0;
    if (delta.tabRun !== now.run || now.type !== 'string' || (!starts && delta.offset !== loaded?.length)) {
      return now;
    }
    return {
      ...now,
      string: {
        length: delta.length,
        loaded: starts || loaded === undefined ? delta.bytes : joined(loaded, delta.bytes),
      },
      ...(delta.changed ? { changedWhileRead: true } : {}),
    };
  });
}

let hearingStrings = false;

/** Hears the parts of the strings, once: each goes to the tab whose value it is, while that value is a string. */
function hearStringParts(): void {
  if (hearingStrings) {
    return;
  }
  hearingStrings = true;
  window.datardo.onRead((delta: ReadDelta) => {
    const tab = delta.read.slice(0, -':value'.length);
    const part = delta.result;
    if (
      delta.read.endsWith(':value') &&
      valueTabOf(tab)?.type === 'string' &&
      part !== null &&
      typeof part === 'object'
    ) {
      addStringPart(tab, part as StringDelta);
    }
  });
}

/**
 * Starts the read of the string in the core, part after part, or resumes it where it paused (**Load more**, **Load the
 * whole value**); the parts come as they are read, and the tab follows how the read ends.
 */
async function readString(tab: string, run: number, args: Json, resume: boolean): Promise<void> {
  const state = valueTabOf(tab);
  if (state === undefined) {
    return;
  }
  hearStringParts();
  const result = await window.datardo.start({
    feature: featureId('value.read-string'),
    target: keyTarget(state.where),
    place: 'toolbar',
    args,
    read: valueRead(tab),
    ...(resume ? { resume } : {}),
  });
  if (!isCurrent(tab, run)) {
    return;
  }
  if (result.kind !== 'read') {
    failed(tab, run, result);
    return;
  }
  if (result.result !== null && typeof result.result === 'object') {
    addStringPart(tab, result.result as StringDelta);
  }
  changeValue(tab, (now) => (now.run === run ? { ...now, loadingMore: false } : now));
}

/** The first page of the type, once its count is known. */
async function readFirstPage(tab: string, run: number, type: ValueType, count: number): Promise<void> {
  if (type === 'string') {
    if (count === 0) {
      changeValue(tab, (now) =>
        now.run === run ? { ...now, string: { length: 0, loaded: new Uint8Array() }, loadingMore: false } : now,
      );
      return;
    }
    await readString(tab, run, { form: 'full', length: count, tabRun: run }, false);
    return;
  }
  if (type === 'hash' || type === 'set') {
    // While the rows of before the refresh stay, so does **Load more** as it was.
    changeValue(tab, (now) => ({
      ...now,
      scan: { calls: 0, before: true },
      loadingMore: true,
      ...(now.rows.length === 0 ? {} : { moreBefore: hasMore(now) }),
    }));
    await continueScan(tab, run, false);
    return;
  }
  const state = valueTabOf(tab);
  if (state !== undefined) {
    await readFirstOrdered(tab, run, firstArgs(state));
  }
}

/**
 * The tab once `TYPE` and the count are known: the selection is kept (it holds names, and only the rows read again are
 * drawn selected) except in a list, whose indexes may name other elements now; a type that changed drops what was read,
 * the sort, the formats, the order and range of the pages and the section, and keeps the old type for the notice; the
 * text typed stays only when the refresh is not the tab's own. Of the same type, what was read stays on screen until
 * the first page replaces it, and **Load more** waits for it.
 */
function readAgain(state: ValueTab, type: string, count: number, keepsDraft: boolean): ValueTab {
  const {
    draft,
    line,
    editing: _editing,
    string,
    scan,
    next,
    was: _was,
    found: _found,
    problem,
    beyond,
    inRange,
    sort,
    rows,
    moreBefore: _moreBefore,
    ...rest
  } = state;
  const changed = state.type !== '' && state.type !== type;
  const { first: _first, groups: _groups, ...kept } = rest;
  const stays = {
    ...(string === undefined ? {} : { string }),
    ...(scan === undefined ? {} : { scan }),
    ...(next === undefined ? {} : { next }),
    ...(problem === undefined ? {} : { problem }),
    ...(beyond === undefined ? {} : { beyond }),
    ...(inRange === undefined ? {} : { inRange }),
  };
  return {
    ...(changed ? { ...kept, typed: {}, section: 'entries' as const } : { ...rest, ...stays }),
    type,
    count,
    status: 'ready',
    rows: changed ? [] : rows,
    loadingMore: !changed,
    ownRefresh: false,
    ...(type === 'list' ? { selection: { keys: new Set<string>() } } : {}),
    ...(changed ? { was: state.type, choices: {} } : sort === undefined ? {} : { sort }),
    ...(keepsDraft && draft !== undefined ? { draft } : {}),
    ...(keepsDraft && line !== undefined ? { line } : {}),
  };
}

/** Starts a read of the value from the start: `TYPE`, the count, and the first page with the same filter. */
export async function loadValue(tab: string): Promise<void> {
  let run = 0;
  changeValue(tab, (state) => {
    run = state.run + 1;
    const { error: _error, changedWhileRead: _changed, ...rest } = state;
    return { ...rest, run, status: state.status === 'ready' ? 'ready' : 'loading' };
  });
  const state = valueTabOf(tab);
  if (state === undefined) {
    return;
  }
  const check = await read(state.where, 'value.check', null);
  if (!isCurrent(tab, run)) {
    return;
  }
  if (check.kind !== 'read') {
    failed(tab, run, check);
    return;
  }
  await afterCheck(tab, run, (check.result as { readonly type: string }).type);
}

async function afterCheck(tab: string, run: number, type: string): Promise<void> {
  const state = valueTabOf(tab);
  if (state === undefined) {
    return;
  }
  const keepsDraft = state.draft !== undefined && !state.ownRefresh;
  if (type === 'none') {
    changeValue(tab, (now) => ({ ...now, status: 'gone', ownRefresh: false }));
    return;
  }
  if (keepsDraft && state.type !== '' && state.type !== type) {
    changeValue(tab, (now) => ({ ...now, status: 'ready', found: type, ownRefresh: false }));
    return;
  }
  if (!isValueType(type)) {
    changeValue(tab, (now) => ({ ...readAgain(now, type, 0, false), rows: [], loadingMore: false }));
    return;
  }
  const count = await read(state.where, 'value.count', { type });
  if (!isCurrent(tab, run)) {
    return;
  }
  if (count.kind !== 'read') {
    failed(tab, run, count);
    return;
  }
  const total = (count.result as ValueCount).count;
  changeValue(tab, (now) => readAgain(now, type, total, keepsDraft));
  const groups = type === 'stream' && valueTabOf(tab)?.section === 'groups' ? loadGroups(tab) : Promise.resolve();
  await Promise.all([groups, readFirstPage(tab, run, type, total)]);
}

/** **Load more**: the next part of a string, another run of a scan, or the next page of the other types. */
export async function loadMore(tab: string): Promise<void> {
  const state = valueTabOf(tab);
  if (state === undefined || state.loadingMore) {
    return;
  }
  const run = state.run;
  if (state.type === 'string' && state.string !== undefined) {
    await loadParts(tab, false);
    return;
  }
  if (state.scan !== undefined) {
    if (state.scan.ended === 'paused') {
      changeValue(tab, (now) =>
        now.scan === undefined ? now : { ...now, scan: { calls: now.scan.calls }, loadingMore: true },
      );
      await continueScan(tab, run, true);
    }
    return;
  }
  if (state.next !== undefined) {
    changeValue(tab, (now) => ({ ...now, loadingMore: true }));
    await readOrdered(tab, run);
  }
}

/**
 * **Load more** (the next part) or **Load the whole value** (every part left, one after the other): the core goes on
 * with the string's read from where it paused.
 */
async function loadParts(tab: string, whole: boolean): Promise<void> {
  const state = valueTabOf(tab);
  if (state?.type !== 'string' || state.string === undefined || isWhole(state.string) || state.loadingMore) {
    return;
  }
  changeValue(tab, (now) => ({ ...now, loadingMore: true }));
  await readString(tab, state.run, { form: 'full', whole, tabRun: state.run }, true);
}

/** **Load the whole value**: every part of the string left, one after the other. */
export async function loadWhole(tab: string): Promise<void> {
  await loadParts(tab, true);
}

/** `Enter` in **Filter fields**: what is typed becomes the filter, and the scan starts again from cursor 0. */
export async function applyFilter(tab: string): Promise<void> {
  let run = 0;
  changeValue(tab, (state) => {
    run = state.run + 1;
    const { moreBefore: _moreBefore, ...rest } = state;
    return { ...rest, run, filter: state.field, rows: [], scan: { calls: 0 }, loadingMore: true };
  });
  await continueScan(tab, run, false);
}
