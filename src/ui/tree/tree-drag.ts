/**
 * `tree.drag`: the nodes of the tree being dragged, while they are, for what takes them outside the tree island: the
 * connection island, which opens the connection switcher when the drag rests on it for 600 ms, and the rows of the
 * switcher (`nav.connection-island`). A drop starts `transfer.paste` with what was dragged, on the place dropped on.
 */
import type { Dragged } from '../../features/tree/drag';
import type { Target } from '../../shared/target';
import { startFeature } from '../shell/intent';

let current: Dragged | undefined;
const listeners = new Set<(dragged: Dragged | undefined) => void>();

/** What is being dragged out of the tree now; none while nothing is. */
export function treeDragged(): Dragged | undefined {
  return current;
}

/** Says that nodes of the tree started, or stopped, being dragged. */
export function setTreeDragged(dragged: Dragged | undefined): void {
  current = dragged;
  for (const listener of listeners) {
    listener(dragged);
  }
}

/** Calls `listener` when a drag of the tree starts or ends; returns what stops it. */
export function onTreeDragged(listener: (dragged: Dragged | undefined) => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/**
 * Pastes what was dragged on the place dropped on (`transfer.paste`); a drag of nodes that do not go together is
 * refused by the core with what it says.
 */
export function pasteDragged(
  dragged: Dragged,
  target: Target,
  element: 'transfer.paste@tree' | 'transfer.paste@connection-switcher',
): void {
  startFeature('transfer.paste', {
    place: element === 'transfer.paste@tree' ? 'tree' : 'connection-switcher',
    target,
    args: dragged.args,
  });
}
