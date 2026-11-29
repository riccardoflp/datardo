import { describe, expect, it } from 'vitest';
import { bannerOf, gapText, secondsToRetry } from '../../../src/features/pubsub/reconnect';
import { stateText } from '../../../src/features/pubsub/show';
import type { PubSubPage, Subscription } from '../../../src/features/pubsub/types';
import { bytes, emptyKept, keptWith, now, offset, pageOf } from './context';

function subscribed(kind: Subscription['kind'], name: string, answered = true): Subscription {
  return { kind, name: bytes(name), answered, received: 0 };
}

const listening: PubSubPage = pageOf({
  pageConnection: 'open',
  subscriptions: [subscribed('channel', 'orders'), subscribed('channel', 'invoices'), subscribed('pattern', 'news:*')],
});

/** The page as the core sends it once its connection closed at `now`. */
const closed: PubSubPage = {
  ...listening,
  pageConnection: 'disconnected',
  disconnectedAt: now,
  tries: 0,
  retryAt: now + 1000,
  subscriptions: listening.subscriptions.map((each) => ({ ...each, answered: false })),
};

describe('pubsub.reconnect', () => {
  it('shows the banner with the time the connection closed, then Listening again with a row Disconnected from … to …', () => {
    expect(bannerOf(closed)).toEqual([
      'The Pub/Sub connection closed at 18:20:00. Messages published since then are not received: Redis does not keep them.',
    ]);
    const back: PubSubPage = {
      ...listening,
      kept: keptWith([{ kind: 'gap', from: now, to: now + 1500 }], emptyKept),
    };
    expect(stateText(back, now + 1500)).toBe('● Listening');
    expect(bannerOf(back)).toBeUndefined();
    const gap = back.kept.listed[0];
    expect(gap?.kind === 'gap' ? gapText(gap, offset) : '').toBe(
      'Disconnected from 18:20:00 to 18:20:01: messages published in between were not received.',
    );
  });

  it('counts the seconds to the next try down, and shows the error of the last try under the banner', () => {
    const failed: PubSubPage = {
      ...closed,
      tries: 1,
      retryAt: now + 3000,
      retryError: 'connect ECONNREFUSED 127.0.0.1:6379',
    };
    expect(secondsToRetry(failed, now + 1000)).toBe(2);
    expect(secondsToRetry(failed, now + 3000)).toBe(1);
    expect(bannerOf(failed)?.[1]).toBe('connect ECONNREFUSED 127.0.0.1:6379');
  });
});
