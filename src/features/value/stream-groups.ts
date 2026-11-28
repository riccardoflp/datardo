/**
 * Feature: value.stream-groups — the **Groups** section of a stream's key tab: the stream's lines, its consumer
 * groups, the consumers of the group selected and the entries it has pending, a page at a time. Nothing here writes.
 * Its reads, `XINFO STREAM`, `XINFO GROUPS`, `XINFO CONSUMERS` and `XPENDING`, are the core's
 * (`core/features/src/value/stream_groups.rs`); here are what they give and the View of the section.
 */
import { groupThousands } from '../../shared/text-units';
import { viewText } from './text';

/** The lines of the stream, as `XINFO STREAM` answers them. */
export interface StreamInfo {
  readonly entries: number;
  readonly lastGeneratedId: string;
  readonly firstEntry?: string;
  readonly lastEntry?: string;
}

/** A consumer group. `lag` is absent before Redis 7.0, or when the server cannot say. */
export interface ConsumerGroup {
  readonly name: string;
  readonly consumers: number;
  readonly pending: number;
  readonly lastDeliveredId: string;
  readonly lag?: number;
}

/** A consumer of a group. `inactiveMs` is absent before Redis 7.2. */
export interface Consumer {
  readonly name: string;
  readonly pending: number;
  readonly idleMs: number;
  readonly inactiveMs?: number;
}

/** An entry a group has pending. */
export interface PendingEntry {
  readonly id: string;
  readonly consumer: string;
  readonly idleMs: number;
  readonly deliveries: number;
}

/** What the reads of the section give. */
export type GroupsRead =
  | { readonly part: 'groups'; readonly stream: StreamInfo; readonly groups: readonly ConsumerGroup[] }
  | {
      readonly part: 'group';
      readonly consumers: readonly Consumer[];
      readonly pendingCount: number;
      readonly pending: readonly PendingEntry[];
    }
  | { readonly part: 'pending'; readonly pending: readonly PendingEntry[] };

/** A time as a time left is written: `850 ms`, `12 s`, `5 min 12 s`, `3 h 2 min`, `2 d 3 h`. */
export function durationText(ms: number): string {
  if (ms < 1000) {
    return `${String(Math.max(0, Math.round(ms)))} ms`;
  }
  const seconds = Math.floor(ms / 1000);
  const steps: readonly (readonly [number, string, number, string])[] = [
    [86_400, 'd', 3600, 'h'],
    [3600, 'h', 60, 'min'],
    [60, 'min', 1, 's'],
  ];
  const step = steps.find(([size]) => seconds >= size);
  if (step === undefined) {
    return `${String(seconds)} s`;
  }
  const [size, unit, smaller, smallerUnit] = step;
  const rest = Math.floor((seconds % size) / smaller);
  return rest === 0
    ? `${String(Math.floor(seconds / size))} ${unit}`
    : `${String(Math.floor(seconds / size))} ${unit} ${String(rest)} ${smallerUnit}`;
}

/** What the section has read so far, and what is selected. */
export interface GroupsState {
  readonly status: 'loading' | 'ready' | 'error';
  readonly error?: string;
  readonly stream?: StreamInfo;
  readonly groups?: readonly ConsumerGroup[];
  readonly group?: string;
  readonly consumers?: readonly Consumer[];
  readonly consumer?: string;
  readonly pending?: readonly PendingEntry[];
  /** How many entries the selection has pending: the group's count, or the consumer's. */
  readonly pendingCount?: number;
}

/** A table of the section: its columns and its rows of text. */
export interface GroupsTable {
  readonly columns: readonly string[];
  readonly rows: readonly (readonly string[])[];
  readonly empty?: string;
}

/** What the section shows, from the top. */
export interface GroupsView {
  readonly status: GroupsState['status'];
  readonly error?: string;
  readonly retry?: { readonly label: string; readonly feature: string };
  readonly lines: readonly (readonly [string, string])[];
  readonly groups?: GroupsTable;
  readonly consumers?: GroupsTable;
  readonly pending?: GroupsTable;
  readonly loadMore?: { readonly label: string; readonly feature: string };
  readonly readOnlyLine: string;
  readonly openConsole: { readonly label: string; readonly feature: string };
}

function streamLines(stream: StreamInfo | undefined): readonly (readonly [string, string])[] {
  if (stream === undefined) {
    return [];
  }
  return [
    ['Entries', groupThousands(stream.entries)],
    ['Last generated ID', stream.lastGeneratedId],
    ['First entry', stream.firstEntry ?? '—'],
    ['Last entry', stream.lastEntry ?? '—'],
  ];
}

function tables(state: GroupsState): Pick<GroupsView, 'groups' | 'consumers' | 'pending' | 'loadMore'> {
  const groups: GroupsTable = {
    columns: ['Group', 'Consumers', 'Pending', 'Last delivered ID', 'Lag'],
    rows: (state.groups ?? []).map((group) => [
      group.name,
      groupThousands(group.consumers),
      groupThousands(group.pending),
      group.lastDeliveredId,
      group.lag === undefined ? '—' : groupThousands(group.lag),
    ]),
    ...((state.groups ?? []).length === 0 ? { empty: viewText.noGroups } : {}),
  };
  if (state.group === undefined) {
    return { groups };
  }
  const inactive = (state.consumers ?? []).some((each) => each.inactiveMs !== undefined);
  const consumers: GroupsTable = {
    columns: inactive ? ['Consumer', 'Pending', 'Idle', 'Inactive'] : ['Consumer', 'Pending', 'Idle'],
    rows: (state.consumers ?? []).map((each) => [
      each.name,
      groupThousands(each.pending),
      durationText(each.idleMs),
      ...(inactive ? [each.inactiveMs === undefined || each.inactiveMs < 0 ? '—' : durationText(each.inactiveMs)] : []),
    ]),
  };
  const entries = state.pending ?? [];
  const pending: GroupsTable = {
    columns: ['ID', 'Consumer', 'Idle', 'Deliveries'],
    rows: entries.map((each) => [each.id, each.consumer, durationText(each.idleMs), groupThousands(each.deliveries)]),
    ...(entries.length === 0 ? { empty: viewText.nothingPending } : {}),
  };
  const more = entries.length > 0 && entries.length < (state.pendingCount ?? 0);
  return {
    groups,
    consumers,
    pending,
    ...(more ? { loadMore: { label: viewText.loadMore, feature: 'value.stream-groups' } } : {}),
  };
}

/** Feature: value.stream-groups — what the section shows; the same on a read-only connection. */
export function view(state: GroupsState): GroupsView {
  const base = {
    status: state.status,
    lines: streamLines(state.stream),
    readOnlyLine: viewText.groupsReadOnly,
    openConsole: { label: viewText.openConsole, feature: 'console.show' },
  };
  if (state.status === 'error') {
    return { ...base, error: state.error ?? '', retry: { label: viewText.retry, feature: 'value.stream-groups' } };
  }
  return state.status === 'loading' ? base : { ...base, ...tables(state) };
}
