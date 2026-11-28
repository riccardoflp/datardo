import { describe, expect, it } from 'vitest';
import { copiedText, plan as copyReply } from '../../../src/features/console/copy-reply';
import type { OutputEntry } from '../../../src/features/console/types';
import type { Outcome, Plan } from '../../../src/shared/feature';
import { bulk, bytes, cacheLocal, consoleContext, consoleOn, consoleState } from './context';

function planOf(outcome: Outcome): Plan {
  if (outcome.kind !== 'run') {
    throw new Error(`Expected a plan, got ${JSON.stringify(outcome)}`);
  }
  return outcome.plan;
}

function entry(id: number, line: string, overrides: Partial<OutputEntry> = {}): OutputEntry {
  return { id, prompt: 'db0>', line, sentAt: 0, tookMs: 1, protocol: 3, notes: [], ...overrides };
}

describe('console.copy-reply', () => {
  const lrange = entry(1, 'LRANGE queue 0 -1', {
    reply: { kind: 'array', items: Array.from({ length: 1500 }, (_, index) => bulk(String(index))) },
  });

  it('copies every line of the whole reply, also the parts the output has not drawn', () => {
    const copied = copiedText(lrange, 'reply')?.split('\n') ?? [];
    expect(copied.length).toBe(1500);
    expect(copied[1499]).toBe('1500) "1499"');
  });

  it('copies a value without its quotes and with its escapes undone, or in hexadecimal', () => {
    const greeting = entry(2, 'GET greeting', { reply: bulk('hello world') });
    expect(copiedText(greeting, 'value', { line: 0, string: 0 })).toBe('hello world');
    const json = entry(3, 'GET json', { reply: bulk('{"a":"b"}\n') });
    expect(copiedText(json, 'value', { line: 0, string: 0 })).toBe('{"a":"b"}\n');
    const binary = entry(4, 'GET bin', { reply: { kind: 'bulk', bytes: bytes(0x00, 0xff, 0x41) } });
    expect(copiedText(binary, 'value', { line: 0, string: 0 })).toBe('00ff41');
  });

  it('copies the command AUTH app *** as the output shows it: the password was never kept', () => {
    const auth = entry(5, 'AUTH app ***', { reply: { kind: 'simple', text: 'OK' } });
    expect(copiedText(auth, 'command')).toBe('AUTH app ***');
  });

  it('writes nothing but the app step, sends nothing to the server, and says Copied.', () => {
    const state = consoleState([consoleOn(cacheLocal, { entries: [entry(2, 'GET greeting', { reply: bulk('hi') })] })]);
    const copied = planOf(
      copyReply(consoleContext('console.copy-reply', state), { args: { variant: 'reply', entry: 2 } }),
    );
    expect(copied.steps).toEqual([
      {
        kind: 'app',
        text: 'copy the reply of GET greeting to the clipboard',
        action: 'nav.copy',
        args: { text: '"hi"' },
      },
    ]);
    expect(copied.after).toEqual([{ kind: 'notify', level: 'success', text: 'Copied.' }]);
    const fromGoTo = planOf(copyReply(consoleContext('console.copy-reply', state), { args: 'command' }));
    expect(fromGoTo.steps[0]).toMatchObject({ args: { text: 'GET greeting' } });
  });
});
