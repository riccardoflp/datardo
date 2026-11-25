/**
 * The one timer the runtime uses, for `sleep(ms)`: given to the bundle alone (the script has no timers), and kept by
 * the process of the run, which calls it back when its time has come.
 */
import { host } from './host';

/** Calls `callback` after `milliseconds`. */
export function setTimeout(callback: () => void, milliseconds?: number): number {
  host.sleep(Math.max(0, Number(milliseconds) || 0), callback);
  return 0;
}
