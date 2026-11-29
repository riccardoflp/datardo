/**
 * What the cards of the playground area share: a playground as the app's state holds it, a run in progress and the
 * result of the last one, and the reading of the playgrounds from the app's state.
 *
 * The playgrounds are the part of the app's state named `playgrounds` (`src/shared/state/playgrounds.ts`), by tab,
 * which the core keeps (D51: one run at a time, across every playground tab).
 */
import { type TabId } from '../../shared/ids';
import type { PlaygroundRun, PlaygroundState, PlaygroundsState } from '../../shared/state/playgrounds';
import type { AppState } from '../../shared/state';
import type { Tab } from '../../shared/state/tabs';

export type {
  PlaygroundRun,
  PlaygroundState,
  PlaygroundsState,
  ResultLayout,
  RunError,
  RunPart,
  RunResult,
  RunValue,
  TextRange,
} from '../../shared/state/playgrounds';

/** The playgrounds in the app's state (the part named `playgrounds`). */
export function playgroundsOf(state: AppState): PlaygroundsState {
  return state.playgrounds;
}

/** The run in progress, in whichever playground tab (D51: one at a time). */
export function runInProgress(state: AppState): PlaygroundRun | undefined {
  return Object.values(playgroundsOf(state)).find((each) => each.run !== undefined)?.run;
}

/** A playground tab: its tab, with what it shows. */
export type PlaygroundTab = Tab & { readonly shows: Extract<Tab['shows'], { kind: 'playground' }> };

/** The playground tab with this identifier, when it is open. */
export function playgroundTab(state: AppState, tab: TabId | undefined): PlaygroundTab | undefined {
  const found = state.tabs.tabs.find((each) => each.id === tab);
  return found?.shows.kind === 'playground' ? (found as PlaygroundTab) : undefined;
}

/** Whether a playground has unsaved changes: its text differs from its file, or from the text it opened with. */
export function hasUnsavedChanges(playground: PlaygroundState): boolean {
  return playground.text !== playground.savedText;
}

/** The button of a playground: `Local › shop`, followed by `(read-only)` on a read-only connection. */
export function targetLabel(connection: string, database: string, readOnly: boolean): string {
  return `${connection} › ${database}${readOnly ? ' (read-only)' : ''}`;
}
