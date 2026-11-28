import { emit } from '@tauri-apps/api/event';
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Intent } from '../../../src/shared/bridge';
import { connectionId, featureId, type WorkId } from '../../../src/shared/ids';
import type { AppEvent } from '../../../src/shared/state';
import { bytesTag } from '../../../src/ui/bridge/codec';
import type { ReadDelta } from '../../../src/shared/bridge';
import { eventChannel, readChannel, runsUnderTauri, tauriBridge } from '../../../src/ui/bridge/tauri';

/** The calls the mocked core received, with their arguments as they crossed. */
let calls: { readonly command: string; readonly args: unknown }[] = [];

beforeEach(() => {
  // The tests run in Node: the page's `window` is the global object, as Tauri's mocks expect.
  vi.stubGlobal('window', globalThis);
  calls = [];
  mockIPC(
    (command, args) => {
      calls.push({ command, args });
      switch (command) {
        case 'ping':
          return { name: 'Datardo', version: '0.1.0' };
        case 'start':
          return { kind: 'read', result: { key: { [bytesTag]: 'YQ==' } } };
        case 'export_log':
          return Promise.reject(new Error('The disk is full.'));
        default:
          return null;
      }
    },
    { shouldMockEvents: true },
  );
});

afterEach(() => {
  clearMocks();
  vi.unstubAllGlobals();
});

describe('the bridge over Tauri', () => {
  it('knows that it runs under Tauri', () => {
    expect(runsUnderTauri()).toBe(true);
  });

  it('answers a ping from the core', async () => {
    await expect(tauriBridge().ping()).resolves.toEqual({ name: 'Datardo', version: '0.1.0' });
  });

  it('sends an intent with its bytes encoded and decodes the result', async () => {
    const intent: Intent = {
      feature: featureId('key.copy-name'),
      target: { kind: 'key', connection: connectionId('c1'), database: 0, key: new Uint8Array([97]) },
    };
    const result = await tauriBridge().start(intent);
    expect(calls).toEqual([
      {
        command: 'start',
        args: {
          intent: {
            feature: 'key.copy-name',
            target: { kind: 'key', connection: 'c1', database: 0, key: { [bytesTag]: 'YQ==' } },
          },
        },
      },
    ]);
    expect(result).toEqual({ kind: 'read', result: { key: new Uint8Array([97]) } });
  });

  it('names each command as the core does', async () => {
    const bridge = tauriBridge();
    await bridge.clearLog();
    await bridge.cancel('w1' as WorkId);
    await bridge.dismiss({ kind: 'notification', id: 'n1' });
    expect(calls.map((call) => call.command)).toEqual(['clear_log', 'cancel', 'dismiss']);
    expect(calls[1]?.args).toEqual({ work: 'w1' });
  });

  it('rejects with an Error when the core fails', async () => {
    await expect(tauriBridge().exportLog('line')).rejects.toThrow('The disk is full.');
  });

  it('hears the events of the core until it is stopped', async () => {
    const bridge = tauriBridge();
    const heard: AppEvent[] = [];
    const stop = bridge.onEvent((event) => heard.push(event));
    await bridge.state();
    await emit(eventChannel, { slice: 'runner', type: 'log-cleared' });
    stop();
    await emit(eventChannel, { slice: 'runner', type: 'log-cleared' });
    expect(heard).toEqual([{ slice: 'runner', type: 'log-cleared' }]);
  });

  it('hears what the calls of a continuing read give, decoded, and stops a read by its identifier', async () => {
    const bridge = tauriBridge();
    const heard: ReadDelta[] = [];
    const stop = bridge.onRead((delta) => heard.push(delta));
    await bridge.state();
    await emit(readChannel, { read: 't1:scan', result: { key: { [bytesTag]: 'YQ==' } } });
    stop();
    await emit(readChannel, { read: 't1:scan', result: null });
    expect(heard).toEqual([{ read: 't1:scan', result: { key: new Uint8Array([97]) } }]);
    await bridge.stopRead('t1:scan', true);
    expect(calls.at(-1)).toEqual({ command: 'stop_read', args: { read: 't1:scan', forget: true } });
  });
});
