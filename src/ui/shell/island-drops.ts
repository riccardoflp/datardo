/**
 * The drops of `nav.connection-island`: nodes of the tree dragged (`tree.drag`) and resting on the connection island
 * for 600 ms open the connection switcher, as a click does, without its filter taking the focus. The switcher opened
 * for a drag closes when the drag leaves it and the island, and when the drag ends, dropped or not (`Escape`
 * included). A drop on the island itself does nothing.
 */
import { useEffect, useRef } from 'react';
import { onTreeDragged, treeDragged } from '../tree/tree-drag';

/** The element a drag of the tree rests on to open the connection switcher: the connection island. */
export const islandDropElement = 'tree.drag@connection-island';

/** How long a drag rests on the connection island before the switcher opens, in ms (Datardo's choice). */
export const restMs = 600;

/** Whether the point is on the element of a selector. */
function isOn(selector: string, x: number, y: number): boolean {
  const box = document.querySelector(selector)?.getBoundingClientRect();
  return box !== undefined && x >= box.left && x <= box.right && y >= box.top && y <= box.bottom;
}

/** Whether the point is on the island, on the switcher, or in the gap between them. */
function isOnIslandOrSwitcher(x: number, y: number): boolean {
  const island = document.querySelector('[data-island="connection"]')?.getBoundingClientRect();
  const switcher = document.querySelector('[data-switcher]')?.getBoundingClientRect();
  if (island === undefined || switcher === undefined) {
    return isOn('[data-island="connection"]', x, y);
  }
  const left = Math.min(island.left, switcher.left);
  const right = Math.max(island.right, switcher.right);
  return x >= left && x <= right && y >= island.top && y <= switcher.bottom;
}

/**
 * Opens the connection switcher for a drag that rests on the connection island (`open`), and closes it (`close`) when
 * the drag leaves the island and the switcher, or ends, when it was opened for that drag.
 */
export function useDragOpensSwitcher(open: () => void, close: () => void): void {
  const timer = useRef<number | undefined>(undefined);
  const opened = useRef(false);
  useEffect(() => {
    const stop = (): void => {
      if (timer.current !== undefined) {
        window.clearTimeout(timer.current);
        timer.current = undefined;
      }
    };
    const closeOpened = (): void => {
      if (opened.current) {
        opened.current = false;
        close();
      }
    };
    const over = (event: DragEvent): void => {
      if (treeDragged() === undefined) {
        return;
      }
      if (opened.current) {
        if (!isOnIslandOrSwitcher(event.clientX, event.clientY)) {
          closeOpened();
        }
        return;
      }
      if (!isOn('[data-island="connection"]', event.clientX, event.clientY)) {
        stop();
        return;
      }
      timer.current ??= window.setTimeout(() => {
        timer.current = undefined;
        if (treeDragged() !== undefined) {
          opened.current = true;
          open();
        }
      }, restMs);
    };
    const ended = onTreeDragged((dragged) => {
      if (dragged === undefined) {
        stop();
        closeOpened();
      }
    });
    // A drag entering an element fires dragenter, then dragover as long as it moves or rests: both are followed.
    document.addEventListener('dragenter', over);
    document.addEventListener('dragover', over);
    return () => {
      stop();
      ended();
      document.removeEventListener('dragenter', over);
      document.removeEventListener('dragover', over);
    };
  }, [open, close]);
}
