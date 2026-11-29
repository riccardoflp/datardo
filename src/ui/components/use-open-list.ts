/**
 * Whether the list of a select is open, and what closes it besides a choice: `Esc` (before a dialog around it takes the
 * key, so that the dialog stays open), a press outside the select and its list, the window resized, and a scroll of
 * the page under it.
 */
import { useCallback, useEffect, useState } from 'react';

/** The state of an open list and what opens and closes it. */
export interface OpenList {
  readonly open: boolean;
  readonly show: () => void;
  readonly close: () => void;
}

/** Whether an event happened in the select or in its open list. */
function inside(target: EventTarget | null, trigger: HTMLElement | null): boolean {
  if (!(target instanceof Node) || trigger === null) {
    return false;
  }
  const list = trigger.getAttribute('aria-controls');
  return trigger.contains(target) || (list !== null && document.getElementById(list)?.contains(target) === true);
}

/** The open state of the list of the select `trigger`. */
export function useOpenList(trigger: HTMLElement | null): OpenList {
  const [open, setOpen] = useState(false);
  const show = useCallback(() => {
    setOpen(true);
  }, []);
  const close = useCallback(() => {
    setOpen(false);
  }, []);
  useEffect(() => {
    if (!open) {
      return undefined;
    }
    const onKey = (event: KeyboardEvent): void => {
      if (event.key === 'Escape' && event.target === trigger) {
        event.preventDefault();
        event.stopPropagation();
        setOpen(false);
      }
    };
    const onPress = (event: PointerEvent): void => {
      if (!inside(event.target, trigger)) {
        setOpen(false);
      }
    };
    const onScroll = (event: Event): void => {
      if (!inside(event.target, trigger)) {
        setOpen(false);
      }
    };
    // On the window and while capturing: before Radix's dialog, which listens on the document.
    addEventListener('keydown', onKey, true);
    addEventListener('pointerdown', onPress, true);
    addEventListener('scroll', onScroll, true);
    addEventListener('resize', close);
    return () => {
      removeEventListener('keydown', onKey, true);
      removeEventListener('pointerdown', onPress, true);
      removeEventListener('scroll', onScroll, true);
      removeEventListener('resize', close);
    };
  }, [open, close, trigger]);
  return { open, show, close };
}
