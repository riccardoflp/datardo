/**
 * `node:vm` as the runtime uses it, in QuickJS: the context of a run is QuickJS's own, fresh for each run, so the
 * names of the runtime are defined on its global object, the names QuickJS has and Node's context has not are taken
 * off, and the script runs as global code named `playground.js` (the host names it so, as the runtime reads the lines
 * of its frames).
 */
import { absentNames } from '../../../src/features/playground/runtime';
import { host } from './host';

/** What QuickJS defines that the context of a run in Node lacks. */
const quickJsOnly: readonly string[] = ['performance', 'navigator', 'gc', 'os', 'std', 'scriptArgs'];

/** The names of the runtime: the context is the global object itself. */
export function createContext(context: object): object {
  return context;
}

/** Defines the names of `context` on the global object, then runs `code` there. */
export function runInContext(code: string, context: object): unknown {
  for (const name of [...absentNames, ...quickJsOnly]) {
    Reflect.deleteProperty(globalThis, name);
  }
  for (const key of Reflect.ownKeys(context)) {
    const descriptor = Object.getOwnPropertyDescriptor(context, key);
    if (descriptor !== undefined) {
      Object.defineProperty(globalThis, key, { ...descriptor, configurable: true });
    }
  }
  return host.evaluate(code);
}
