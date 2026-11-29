import { describe, expect, it } from 'vitest';
import { view as inspect } from '../../../src/features/pubsub/inspect';
import type { Message } from '../../../src/features/pubsub/types';
import { appLink, emptyKept, eventRowOf, messageOf, now, offset, pageOf } from './context';

const abc = '{"e":"u","d":{"_id":"abc"},"f":["qty"]}';

describe('pubsub.event-rows', () => {
  it('lists in the inspector island, for a row with 3 channels, the three channels with the time of each', () => {
    const messages: readonly Message[] = [
      messageOf(1, 'app:orders', abc, now),
      messageOf(2, 'app:tenant1::orders', abc, now + 1),
      messageOf(3, 'app:orders::abc', abc, now + 2),
    ];
    const event = {
      operation: 'update',
      collection: 'orders',
      document: '"abc"',
      fields: ['qty'],
      channelKind: 'collection',
    } as const;
    const kept = { ...emptyKept, link: appLink, listed: [eventRowOf(event, messages)], next: 4 };
    const shown = inspect({ page: pageOf({ kept, inspected: 1 }) });
    expect(shown?.kind === 'message' ? shown.channels?.items : undefined).toEqual([
      { channel: 'app:orders', received: '2025-11-17 18:20:00.000' },
      { channel: 'app:tenant1::orders', received: '2025-11-17 18:20:00.001' },
      { channel: 'app:orders::abc', received: '2025-11-17 18:20:00.002' },
    ]);
    expect(offset).toBe(60);
  });
});
