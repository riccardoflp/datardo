/**
 * The part of the app's state about the undo history, as the cards of this area read it. The state itself, its events
 * and its reducer are in `src/shared/state/undo.ts`, one of the parts of `AppState`; they are named again here for the
 * features and their tests.
 */

export { initialUndoState, reduceUndo } from '../../../shared/state/undo';
export type { PageMessage, UndoEvent, UndoState } from '../../../shared/state/undo';
