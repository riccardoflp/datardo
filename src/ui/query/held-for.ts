/**
 * **Cancel** in place of the run button of a collection tab shows 400 ms after what it started began, so that the
 * button of a query that answers at once does not flicker (`runner.cancel`).
 */
import { useEffect, useState } from 'react';

/** How long a query runs before **Cancel** takes the place of its button. */
export const cancelAfterMs = 400;

/** Whether `on` has held for `ms`: false again as soon as it stops. */
export function useHeldFor(on: boolean, ms: number): boolean {
  const [held, setHeld] = useState(false);
  useEffect(() => {
    if (!on) {
      return undefined;
    }
    const timer = setTimeout(() => {
      setHeld(true);
    }, ms);
    return () => {
      clearTimeout(timer);
      setHeld(false);
    };
  }, [on, ms]);
  return on && held;
}
