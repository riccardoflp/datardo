/**
 * Feature: search.show
 *
 * The Search documents page: one page tab per MongoDB connection where the user types a text, chooses where to look
 * for it, and gets the documents that contain it, grouped by collection, while the collections are still being read.
 * `view` says what the page shows from its state; the tab the rail, the tree, Go to and the tool `open_search` open,
 * with the scope of the node it was started on and the search the tool asks for, is the core's
 * (`core/features/src/search/show.rs`).
 *
 * The text, the mode, the scope and the options (`SearchInput`) are kept with the tab and restored with it; the
 * results are not.
 */
import type { ConnectionId } from '../../shared/ids';
import { groupsOf, type GroupView } from './model/groups';
import { isRunning } from './model/run';
import { emptyText, summaryText } from './model/summary';
import { text, wanted } from './text';
import { readLimits, type ReadLimit, type SearchInput, type SearchMode, type SearchRun } from './types';

/** The page's name in its tab: **Search documents**. */
export const searchPage = 'search';

/** A collection or a view of the database chosen in **In**, as the tree island last read it. */
export interface ListedName {
  readonly name: string;
  readonly view: boolean;
}

/** What the page is drawn from. */
export interface SearchPageState {
  readonly connection: ConnectionId;
  readonly input: SearchInput;
  /** The databases of the connection, as the tree island last read them. */
  readonly databases: readonly string[];
  /** The collections and views of the database of **In**, as the tree island last read them. */
  readonly collections: readonly ListedName[];
  readonly readOnly: boolean;
  /** The last search, or the one that runs. */
  readonly run?: SearchRun;
  /** Why the last **Search** could not start: a blank text, a regular expression that is not valid. */
  readonly error?: string;
  /** The groups folded, by `database.collection`. */
  readonly folded: readonly string[];
  readonly selected?: { readonly key: string; readonly idText: string };
}

/** A choice of a list. */
export interface Choice<Value> {
  readonly value: Value;
  readonly label: string;
}

/** What the page shows, from the top. */
export interface SearchPageView {
  readonly searchRow: {
    readonly text: { readonly value: string; readonly placeholder: string; readonly focused: boolean };
    readonly mode: {
      readonly value: SearchMode;
      readonly tooltip: string;
      readonly choices: readonly Choice<SearchMode>[];
    };
    /** **Search**, which is **Stop** while a search runs. */
    readonly button: { readonly label: string; readonly stops: boolean };
  };
  readonly scopeRow: {
    /** **In**: `''` is **Every database**. */
    readonly in: { readonly label: string; readonly value: string; readonly choices: readonly Choice<string>[] };
    /** **Collections**, when a database is chosen: `''` is **All collections**. */
    readonly collections?: {
      readonly label: string;
      readonly choices: readonly (Choice<string> & { readonly ticked: boolean; readonly view: boolean })[];
    };
  };
  readonly optionsRow: {
    readonly matchCase: { readonly label: string; readonly checked: boolean };
    readonly fieldNames: { readonly label: string; readonly tooltip: string; readonly checked: boolean };
    readonly views: {
      readonly label: string;
      readonly tooltip: string;
      readonly checked: boolean;
      readonly enabled: boolean;
    };
    readonly read: {
      readonly label: string;
      readonly after: string;
      readonly value: ReadLimit;
      readonly choices: readonly Choice<ReadLimit>[];
    };
    readonly summary?: string;
  };
  readonly error?: string;
  readonly empty?: string;
  readonly groups: readonly GroupView[];
  readonly readOnly: boolean;
}

function scopeRow(state: SearchPageState): SearchPageView['scopeRow'] {
  const { database, collections } = state.input;
  const databases = [
    { value: '', label: text.scope.everyDatabase },
    ...state.databases.map((name) => ({ value: name, label: name })),
  ];
  const inList = { label: text.scope.in, value: database ?? '', choices: databases };
  if (database === undefined) {
    return { in: inList };
  }
  const all = { value: '', label: text.scope.allCollections, ticked: collections.length === 0, view: false };
  const each = state.collections.map((listed) => ({
    value: listed.name,
    label: listed.name,
    ticked: collections.includes(listed.name),
    view: listed.view,
  }));
  return { in: inList, collections: { label: text.scope.collections, choices: [all, ...each] } };
}

function optionsRow(state: SearchPageState): SearchPageView['optionsRow'] {
  const { input, run: last } = state;
  return {
    matchCase: { label: text.options.matchCase, checked: input.matchCase },
    fieldNames: { label: text.options.fieldNames, tooltip: text.options.fieldNamesTooltip, checked: input.fieldNames },
    views: {
      label: text.options.views,
      tooltip: text.options.viewsTooltip,
      checked: input.views,
      // A ticked view is always read: **Views** says nothing while collections are ticked.
      enabled: input.database === undefined || input.collections.length === 0,
    },
    read: {
      label: text.options.read,
      after: text.options.perCollection,
      value: input.read,
      choices: readLimits.map((limit) => ({ value: limit, label: text.options.limits[limit] })),
    },
    ...(last === undefined ? {} : { summary: summaryText(last) }),
  };
}

/** Feature: search.show — what the page shows. */
export function view(state: SearchPageState): SearchPageView {
  const { input, run: last } = state;
  const running = last !== undefined && isRunning(last);
  const failed = state.error ?? last?.error;
  const empty = last === undefined ? undefined : emptyText(last);
  return {
    searchRow: {
      text: { value: input.text, placeholder: text.placeholder[input.mode], focused: last === undefined },
      mode: {
        value: input.mode,
        tooltip: text.mode.tooltip,
        choices: [
          { value: 'contains', label: text.mode.contains },
          { value: 'regex', label: text.mode.regex },
        ],
      },
      button: { label: running ? text.stop : text.search, stops: running },
    },
    scopeRow: scopeRow(state),
    optionsRow: optionsRow(state),
    ...(failed === undefined ? {} : { error: failed }),
    ...(empty === undefined ? {} : { empty }),
    groups: last === undefined ? [] : groupsOf(state, last),
    readOnly: state.readOnly,
  };
}

/** What `Enter` and **Search** start with: the search, or the message of the error line, and nothing read. */
export function searchStart(
  input: SearchInput,
): { readonly kind: 'start' } | { readonly kind: 'error'; readonly message: string } {
  const looking = wanted(input.text, input.mode, input.matchCase);
  return looking.kind === 'error' ? looking : { kind: 'start' };
}
