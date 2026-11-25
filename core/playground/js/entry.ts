/**
 * The runtime of the playground as the process of a run loads it into QuickJS (`playground.runtime`, D78, Q150): the
 * same TypeScript as in Node (`src/main/playground/script.ts`), with `node:vm`, `node:crypto` and the timer of `sleep`
 * given by the host. It leaves one name on the global object, `__datardoRuntime`, whose `start` takes it off before
 * the script runs.
 *
 * The core parses no JavaScript: the text of a run comes as written, and `start` rewrites it first
 * (`playground.rewrite`, with the same code of `src/shared/playground` as in Node); a text that does not parse ends the
 * run at once with its syntax error, on the line of the script, as `playground.run` made it in TypeScript. And
 * `statements` gives the statements of a script (`playground.statements`), which **Run statement** needs.
 */
import type { RunError } from '../../../src/features/playground/types';
import type { ToRun } from '../../../src/features/playground/runtime';
import { text } from '../../../src/features/playground/text';
import { runScript } from '../../../src/main/playground/script';
import { rewrittenScript } from '../../../src/shared/playground/rewrite';
import { scriptStatements } from '../../../src/shared/playground/statements';
import { host } from './host';

/** Gives what receives the core's answers (`ToRun`, as JSON text). */
type Receive = (message: string) => void;

/** The first message of a run from the Rust core: the text to run, as written. */
interface StartText {
  readonly kind: string;
  readonly text: string;
  readonly database: string;
  readonly firstLine: number;
}

const global = globalThis as unknown as Record<string, unknown>;

global['__datardoRuntime'] = {
  /** Runs the script of the message `start` (JSON text), and gives what receives the core's answers. */
  start(message: string): Receive {
    delete global['__datardoRuntime'];
    const start = JSON.parse(message) as StartText;
    if (start.kind !== 'start') {
      throw new Error('The first message of a run is start');
    }
    const rewritten = rewrittenScript(start.text);
    if (rewritten.kind === 'syntax-error') {
      const error: RunError = {
        message: text.run.syntaxError(rewritten.message),
        line: start.firstLine + rewritten.line - 1,
      };
      host.post(JSON.stringify({ kind: 'failed', error, database: start.database }));
      return () => undefined;
    }
    const receive = runScript({ code: rewritten.code, database: start.database, firstLine: start.firstLine }, (out) => {
      host.post(JSON.stringify(out));
    });
    return (answer) => {
      receive(JSON.parse(answer) as ToRun);
    };
  },
  /** The statements of a script (JSON text of `Statement[]`), none for a script that does not parse. */
  statements(source: string): string {
    delete global['__datardoRuntime'];
    return JSON.stringify(scriptStatements(source));
  },
};
