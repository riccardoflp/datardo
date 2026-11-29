import { describe, expect, it } from 'vitest';
import { view as messages } from '../../../src/features/pubsub/messages';
import { arrived, keptWith, now, pageOf } from './context';

describe('pubsub.keep', () => {
  it('says under the table that the oldest message was dropped by the limit of 10,000', () => {
    const kept = keptWith(
      Array.from({ length: 3 }, (_, index) => arrived('orders', `m${String(index + 2)}`, now + index)),
      { listed: [], held: [], paused: false, dropped: 1, next: 2 },
    );
    const page = pageOf({ kept, subscriptions: [] });
    expect(messages({ page, now, range: { start: 0, count: 1 } }).dropped).toBe(
      'The list keeps the last 10,000 messages: 1 older one was dropped.',
    );
  });
});
