/**
 * The bridge when Datardo runs on Tauri (D75): `window.datardo` made of the Rust core's commands
 * (`core/app/src/bridge.rs`) and its channel of events, with the same {@link Bridge} as Electron's preload. Every value
 * received is decoded and every value sent encoded (`codec.ts`), so that bytes and `bigint` cross as they did.
 */
import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { isPingReply, type Bridge, type ExportResult, type IntentResult, type ReadDelta } from '../../shared/bridge';
import type { AppEvent, AppState } from '../../shared/state';
import { decode, encode } from './codec';

/** The name of the Tauri command of each call of the bridge, as `core/app/src/bridge.rs` names them. */
export const bridgeCommand = {
  ping: 'ping',
  state: 'state',
  start: 'start',
  answer: 'answer',
  cancel: 'cancel',
  dismiss: 'dismiss',
  clearLog: 'clear_log',
  exportLog: 'export_log',
  stopRead: 'stop_read',
} as const;

/** The channel of the app's events, as `bridgeChannel.event` names it. */
export const eventChannel = 'datardo:event';

/** The channel of what the calls of continuing reads give, as `bridgeChannel.read` names it. */
export const readChannel = 'datardo:read';

/** Whether the page runs in Tauri's web view, rather than in Electron's window. */
export function runsUnderTauri(): boolean {
  return '__TAURI_INTERNALS__' in window;
}

/** A rejection of the core as an `Error`, as the preload's calls rejected: Tauri rejects with the command's error. */
function asError(reason: unknown): Error {
  if (reason instanceof Error) {
    return reason;
  }
  return new Error(typeof reason === 'string' ? reason : JSON.stringify(reason));
}

/** Calls a command of the core with its arguments encoded, and gives its reply decoded. */
async function call(command: string, args?: Readonly<Record<string, unknown>>): Promise<unknown> {
  try {
    const reply = await invoke(command, args === undefined ? undefined : (encode(args) as Record<string, unknown>));
    return decode(reply);
  } catch (reason) {
    throw asError(reason);
  }
}

/**
 * The listeners still being registered: the state is asked only once they are, so that an event the core sends
 * between the two is heard (`connectState` applies the events that arrive before the state after it).
 */
const registering = new Set<Promise<unknown>>();

/** Calls `listener` with each payload of `channel`, decoded, until what it returns is called. */
function onChannel(channel: string, listener: (payload: unknown) => void): () => void {
  let stopped = false;
  let unlisten: UnlistenFn | undefined;
  const registered = listen<unknown>(channel, (event) => {
    if (!stopped) {
      listener(decode(event.payload));
    }
  }).then((stop) => {
    if (stopped) {
      stop();
    } else {
      unlisten = stop;
    }
  });
  const settled = registered.finally(() => registering.delete(settled));
  registering.add(settled);
  return () => {
    stopped = true;
    unlisten?.();
  };
}

/** The bridge over Tauri's commands and events. */
export function tauriBridge(): Bridge {
  return {
    ping: async () => {
      const reply = await call(bridgeCommand.ping);
      if (!isPingReply(reply)) {
        throw new Error('The core sent a reply the bridge does not know.');
      }
      return reply;
    },
    state: async () => {
      await Promise.allSettled([...registering]);
      return (await call(bridgeCommand.state)) as AppState;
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
    onRead: (listener) =>
      onChannel(readChannel, (payload) => {
        listener(payload as ReadDelta);
      }),
    onEvent: (listener) =>
      onChannel(eventChannel, (payload) => {
        listener(payload as AppEvent);
      }),
  };
}

/** Installs the bridge as `window.datardo`, before the app draws. */
export function installTauriBridge(): void {
  Object.defineProperty(window, 'datardo', { value: tauriBridge(), configurable: false, writable: false });
}
