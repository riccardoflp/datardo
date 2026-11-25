/**
 * What the process of a run gives the runtime of the playground in QuickJS (`playground.runtime`, D78): the only ways
 * out of the context, set by Rust as `__datardoHost` before the bundle runs and taken off the global object here, so
 * that the script never sees them.
 */

/** The functions Rust gives the bundle. */
export interface Host {
  /** Sends a message of the run (`FromRun`, as JSON text) to the core. */
  readonly post: (message: string) => void;
  /** Runs the rewritten script as global code, its frames named `playground.js`; gives its value (a promise). */
  readonly evaluate: (code: string) => unknown;
  /** `size` random bytes from the system. */
  readonly random: (size: number) => number[];
  /** Calls `callback` once `milliseconds` have passed, while the run waits for nothing else. */
  readonly sleep: (milliseconds: number, callback: () => void) => void;
}

const global = globalThis as unknown as Record<string, unknown>;

/** The host of this run. */
export const host = global['__datardoHost'] as Host;

delete global['__datardoHost'];
