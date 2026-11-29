import { describe, expect, it } from 'vitest';
import { commandWord } from '../../../src/features/pubsub/copy';
import { pauseLabel } from '../../../src/features/pubsub/pause';
import type { PubSubPage, Subscription } from '../../../src/features/pubsub/types';
import { arrived, bytes, emptyKept, keptWith, now, pageOf } from './context';

const orders: Subscription = { kind: 'channel', name: bytes('orders'), answered: true, received: 0 };

function listening(overrides: Partial<PubSubPage> = {}): PubSubPage {
  return pageOf({ pageConnection: 'open', subscriptions: [orders], ...overrides });
}

function arrivedOf(count: number, at = now): ReturnType<typeof arrived>[] {
  return Array.from({ length: count }, (_, index) => arrived('orders', `m${String(index)}`, at + index));
}

describe('pubsub.pause', () => {
  it('holds three messages while paused: no row is added, and the button reads Resume (3)', () => {
    const paused = listening({ kept: keptWith(arrivedOf(3), { ...emptyKept, paused: true }) });
    expect(paused.kept.listed).toEqual([]);
    expect(pauseLabel(paused)).toBe('Resume (3)');
    expect(pauseLabel(listening())).toBe('Pause');
  });
});

describe('pubsub.clear', () => {
  it('the button reads Resume with no number when a cleared page is paused', () => {
    const cleared = listening({ kept: { ...emptyKept, paused: true, next: 1247 } });
    expect(pauseLabel(cleared)).toBe('Resume');
  });
});

describe('pubsub.copy', () => {
  it('writes a message as one word the console reads back, in quotes', () => {
    expect(commandWord(bytes('{"status":"paid"}'))).toBe('"{\\"status\\":\\"paid\\"}"');
  });
});
