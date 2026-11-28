import { describe, expect, it } from 'vitest';
import { bytesTag } from '../../../src/ui/bridge/codec';
import { httpBridge, type HttpTransport } from '../../../src/ui/bridge/http';
import type { AppEvent } from '../../../src/shared/state';

/** A stream of server-sent events a test feeds, and the commands the page posted. */
function fakeCore() {
  const target = new EventTarget();
  const posted: { readonly path: string; readonly body: { stream: number; call: number; args: unknown } }[] = [];
  const send = (type: string, data: unknown): void => {
    target.dispatchEvent(new MessageEvent(type, { data: JSON.stringify(data) }));
  };
  const transport: HttpTransport = {
    openEvents: () => target as EventSource,
    post: (path, body) => {
      posted.push({ path, body: JSON.parse(body) as { stream: number; call: number; args: unknown } });
      return Promise.resolve(new Response(null, { status: 202 }));
    },
  };
  return { transport, posted, send };
}

/** Lets the bridge's awaits run. */
async function settle(): Promise<void> {
  for (let turn = 0; turn < 5; turn += 1) {
    await Promise.resolve();
  }
}

describe('the bridge over the test bridge', () => {
  it('sends a command on the stream the core named, encoded, and gives its reply decoded', async () => {
    const core = fakeCore();
    const bridge = httpBridge(core.transport);
    core.send('hello', { stream: 7 });
    const started = bridge.start({ feature: 'key.copy-name', target: { kind: 'app' } } as never);
    await settle();
    expect(core.posted).toEqual([
      {
        path: '/bridge/start',
        body: { stream: 7, call: 1, args: { intent: { feature: 'key.copy-name', target: { kind: 'app' } } } },
      },
    ]);
    core.send('reply', { call: 1, ok: { kind: 'read', result: { [bytesTag]: 'YQ==' } } });
    await expect(started).resolves.toEqual({ kind: 'read', result: new Uint8Array([97]) });
  });

  it('rejects with the error of the core', async () => {
    const core = fakeCore();
    const bridge = httpBridge(core.transport);
    core.send('hello', { stream: 1 });
    const exported = bridge.exportLog('line');
    await settle();
    core.send('reply', { call: 1, error: 'The disk is full.' });
    await expect(exported).rejects.toThrow('The disk is full.');
  });

  it('gives the listeners only the events after the first state, which holds those before it', async () => {
    const core = fakeCore();
    const bridge = httpBridge(core.transport);
    const heard: AppEvent[] = [];
    bridge.onEvent((event) => heard.push(event));
    core.send('hello', { stream: 1 });
    const state = bridge.state();
    await settle();
    core.send('message', { slice: 'window', type: 'changed', window: { focused: false } });
    core.send('reply', { call: 1, ok: { window: { focused: false } } });
    await state;
    core.send('message', { slice: 'window', type: 'changed', window: { focused: true } });
    expect(heard).toEqual([{ slice: 'window', type: 'changed', window: { focused: true } }]);
  });

  it('rejects what waits when the stream goes, and sends the next calls on the stream opened again', async () => {
    const core = fakeCore();
    const bridge = httpBridge(core.transport);
    core.send('hello', { stream: 1 });
    const waiting = bridge.clearLog();
    await settle();
    core.send('error', {});
    await expect(waiting).rejects.toThrow('The core went away.');
    const next = bridge.clearLog();
    core.send('hello', { stream: 2 });
    await settle();
    expect(core.posted.at(-1)?.body.stream).toBe(2);
    core.send('reply', { call: 2, ok: null });
    await expect(next).resolves.toBeUndefined();
  });

  it('gives the readers what each call of a continuing read gave, decoded, and posts a stop', async () => {
    const core = fakeCore();
    const bridge = httpBridge(core.transport);
    const heard: unknown[] = [];
    const stop = bridge.onRead((delta) => heard.push(delta));
    core.send('hello', { stream: 3 });
    core.send('read', { read: 't1:scan', result: { [bytesTag]: 'YQ==' } });
    stop();
    core.send('read', { read: 't1:scan', result: null });
    expect(heard).toEqual([{ read: 't1:scan', result: new Uint8Array([97]) }]);
    const stopped = bridge.stopRead('t1:scan', false);
    await settle();
    expect(core.posted.at(-1)).toEqual({
      path: '/bridge/stop_read',
      body: { stream: 3, call: 1, args: { read: 't1:scan', forget: false } },
    });
    core.send('reply', { call: 1, ok: null });
    await expect(stopped).resolves.toBeUndefined();
  });
});
