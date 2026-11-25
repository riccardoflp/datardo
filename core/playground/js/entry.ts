/**
 * The runtime of the playground as the process of a run loads it into QuickJS (`playground.runtime`, D78, Q150): the
 * same TypeScript as in Node (`src/main/playground/script.ts`), with `node:vm`, `node:crypto` and the timer of `sleep`
 * given by the host. It leaves one name on the global object, `__datardoRuntime`, whose `start` takes it off before
 * the script runs.
 */
import type { ToRun } from '../../../src/features/playground/runtime';
import { runScript } from '../../../src/main/playground/script';
import { host } from './host';

/** Gives what receives the core's answers (`ToRun`, as JSON text). */
type Receive = (message: string) => void;

const global = globalThis as unknown as Record<string, unknown>;

global['__datardoRuntime'] = {
  /** Runs the script of the message `start` (JSON text), and gives what receives the core's answers. */
  start(message: string): Receive {
    delete global['__datardoRuntime'];
    const start = JSON.parse(message) as ToRun;
    if (start.kind !== 'start') {
      throw new Error('The first message of a run is start');
    }
    const receive = runScript(start, (out) => {
      host.post(JSON.stringify(out));
    });
    return (text) => {
      receive(JSON.parse(text) as ToRun);
    };
  },
};
