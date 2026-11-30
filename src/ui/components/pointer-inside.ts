/**
 * Whether the pointer of a drag event is still inside the element that handles it: a drag leaving a line or a card for
 * one of its children, or for the element around it, fires `dragleave` while the pointer has not left it.
 */
import type { DragEvent } from 'react';

/** Whether the pointer of `event` is inside its `currentTarget`. */
export function pointerInside(event: DragEvent<HTMLElement>): boolean {
  const box = event.currentTarget.getBoundingClientRect();
  return (
    event.clientX >= box.left && event.clientX < box.right && event.clientY >= box.top && event.clientY < box.bottom
  );
}
