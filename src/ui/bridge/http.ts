/**
 * The bridge when the page runs outside Tauri, in the browser of the UI tests (D82): `window.datardo` made of the
 * same commands as `tauri.ts`, carried to the core's test bridge (`core/app/src/test_bridge/http.rs`) on the page's
 * own origin. The core's events and the replies of the commands come on one stream of server-sent events, in the order
 * the core made them; each command is a `POST` answered at once, its reply coming on that stream, so that a command
 * that waits holds no connection of the page. Every value is decoded and encoded by the same codec as over Tauri.
 */
import { isPingReply, type Bridge, type ExportResult, type IntentResult, type ReadDelta } from '../../shared/bridge';
import type { AppEvent, AppState } from '../../shared/state';
import { decode, encode } from './codec';
import { bridgeCommand } from './tauri';

/** Where the core's stream of events and replies is, on the page's origin. */
export const eventsPath = '/bridge/events';

/** Where each command is sent: `/bridge/start`. */
export const commandsPath = '/bridge/';

/** A reply of the core, as its stream carries it. */
interface Reply {
  readonly call: number;
  readonly ok?: unknown;
  readonly error?: string;
}

interface Waiting {
  readonly resolve: (value: unknown) => void;
  readonly reject: (error: Error) => void;
}

/** What the bridge needs of the page: its stream of events and its requests, which a test replaces. */
export interface HttpTransport {
  readonly openEvents: (path: string) => EventSource;
  readonly post: (path: string, body: string) => Promise<Response>;
}

const pageTransport: HttpTransport = {
  openEvents: (path) => new EventSource(path),
  post: (path, body) => fetch(path, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body }),
};

function dataOf(message: Event): unknown {
  return JSON.parse((message as MessageEvent<string>).data) as unknown;
}

/** The bridge over the test bridge's HTTP and server-sent events. */
export function httpBridge(transport: HttpTransport = pageTransport): Bridge {
  const source = transport.openEvents(eventsPath);
  const listeners = new Set<(event: AppEvent) => void>();
  const readers = new Set<(delta: ReadDelta) => void>();
  const waiting = new Map<number, Waiting>();
  let nextCall = 1;
  let opened!: (stream: number) => void;
  let stream = new Promise<number>((resolve) => {
    opened = resolve;
  });
  // The events before the first state the core sends are in that state: they are not given to the listeners again.
  let primed = false;

  source.addEventListener('hello', (message) => {
    opened((dataOf(message) as { stream: number }).stream);
  });
  source.addEventListener('message', (message) => {
    if (!primed) {
      return;
    }
    const event = decode(dataOf(message)) as AppEvent;
    for (const listener of [...listeners]) {
      listener(event);
    }
  });
  source.addEventListener('read', (message) => {
    const delta = decode(dataOf(message)) as ReadDelta;
    for (const reader of [...readers]) {
      reader(delta);
    }
  });
  source.addEventListener('reply', (message) => {
    const reply = dataOf(message) as Reply;
    const call = waiting.get(reply.call);
    waiting.delete(reply.call);
    if (reply.error !== undefined) {
      call?.reject(new Error(reply.error));
    } else {
      call?.resolve(decode(reply.ok));
    }
  });
  source.addEventListener('error', () => {
    // The stream is gone (the core quit, or it restarts): what waited on it gets no reply, and the next calls wait
    // for the stream the page opens again.
    for (const call of waiting.values()) {
      call.reject(new Error('The core went away.'));
    }
    waiting.clear();
    stream = new Promise<number>((resolve) => {
      opened = resolve;
    });
  });

  async function call(command: string, args?: Readonly<Record<string, unknown>>): Promise<unknown> {
    const on = await stream;
    const id = nextCall;
    nextCall += 1;
    const replied = new Promise<unknown>((resolve, reject) => {
      waiting.set(id, { resolve, reject });
    });
    const body = JSON.stringify({ stream: on, call: id, args: args === undefined ? null : encode(args) });
    const response = await transport.post(`${commandsPath}${command}`, body);
    if (!response.ok) {
      waiting.delete(id);
      throw new Error(`The core refused ${command}: ${String(response.status)}.`);
    }
    return replied;
  }

  return {
    ping: async () => {
      const reply = await call(bridgeCommand.ping);
      if (!isPingReply(reply)) {
        throw new Error('The core sent a reply the bridge does not know.');
      }
      return reply;
    },
    state: async () => {
      const state = (await call(bridgeCommand.state)) as AppState;
      primed = true;
      return state;
    },
    start: async (intent) => (await call(bridgeCommand.start, { intent })) as IntentResult,
    answer: async (answer) => {
      await call(bridgeCommand.answer, { answer });
    },
    cancel: async (work) => {
      await call(bridgeCommand.cancel, { work });
    },
    dismiss: async (dismissal) => {
      await call(bridgeCommand.dismiss, { dismissal });
    },
    clearLog: async () => {
      await call(bridgeCommand.clearLog);
    },
    exportLog: async (text) => (await call(bridgeCommand.exportLog, { text })) as ExportResult,
    stopRead: async (read, forget) => {
      await call(bridgeCommand.stopRead, { read, forget });
    },
    onRead: (reader) => {
      readers.add(reader);
      return () => readers.delete(reader);
    },
    onEvent: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
}

/** Installs the bridge as `window.datardo`, before the app draws. */
export function installHttpBridge(): void {
  Object.defineProperty(window, 'datardo', { value: httpBridge(), configurable: false, writable: false });
}
