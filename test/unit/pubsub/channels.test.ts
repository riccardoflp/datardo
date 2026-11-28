import { describe, expect, it } from 'vitest';
import { activeChannels, isReadDue, type ChannelsState } from '../../../src/features/pubsub/channels';
import type { RedisReply } from '../../../src/shared/engine-request';
import { bytes, now, recordedReply } from './context';

// The commands, their replies and their order are the core's (`core/features/src/pubsub/channels.rs`): these are
// the list the window draws from what it kept.

function recorded(part: string): RedisReply {
  return recordedReply('redis-7.4-pubsub-replies', part);
}

const invoices = bytes('datardo-record:invoices');
const orders = bytes('datardo-record:orders');

function listed(counted: boolean, patterns?: number): ChannelsState {
  return {
    names: { command: 'channels', sent: 1, names: [invoices, orders], total: 2 },
    ...(counted
      ? {
          counts: {
            command: 'numsub',
            sent: 1,
            counts: [
              [invoices, 1],
              [orders, 2],
            ],
          },
        }
      : {}),
    ...(patterns === undefined ? {} : { patterns: { command: 'numpat', sent: 1, patterns } }),
  };
}

describe('pubsub.channels', () => {
  it('lists invoices with 1 and orders with 2, with the patterns PUBSUB NUMPAT counted', () => {
    const shown = activeChannels(listed(true, 1), []);
    expect(shown.channels.map((each) => [each.text, each.subscribers])).toEqual([
      ['datardo-record:invoices', 1],
      ['datardo-record:orders', 2],
    ]);
    expect(shown.patterns).toBe('1 pattern subscribed on the server');
  });

  it('says (this page too) of a channel this page is subscribed to by name', () => {
    const subscriptions = [{ kind: 'channel' as const, name: orders, answered: true, received: 0 }];
    const shown = activeChannels(listed(true), subscriptions);
    expect(shown.channels.map((each) => each.thisPage)).toEqual([undefined, '(this page too)']);
  });

  it('says 200 of 12,400 channels when the server listed more than it shows', () => {
    const names = Array.from({ length: 200 }, (_, index) => bytes(`c${String(index).padStart(5, '0')}`));
    expect(activeChannels({ names: { command: 'channels', sent: 2, names, total: 12_400 } }, []).more).toBe(
      '200 of 12,400 channels',
    );
  });

  it('reads nothing while another tab is active or the window hidden, and every 5 seconds otherwise', () => {
    expect(isReadDue(false, true, now - 30_000, now)).toBe(false);
    expect(isReadDue(true, false, now - 30_000, now)).toBe(false);
    expect(isReadDue(true, true, now - 4999, now)).toBe(false);
    expect(isReadDue(true, true, now - 5000, now)).toBe(true);
  });

  it('shows No active channels… on a server with no subscriber', () => {
    expect(activeChannels({ names: { command: 'channels', sent: 1, names: [], total: 0 } }, []).empty).toBe(
      'No active channels: nobody is subscribed to a channel by name.',
    );
  });

  it('shows PUBSUB CHANNELS needs a user that may run it: … to a user whose ACL denies PUBSUB', () => {
    const refused = new TextDecoder().decode(recorded('datardo-record-no-pubsub') as Uint8Array);
    expect(refused.startsWith('NOPERM')).toBe(true);
    expect(activeChannels({ refused }, [])).toEqual({
      channels: [],
      empty: `PUBSUB CHANNELS needs a user that may run it: ${refused}`,
    });
  });

  it('says that the server does not allow PUBSUB CHANNELS on an unknown command or subcommand', () => {
    expect(activeChannels({ refused: "ERR unknown subcommand 'CHANNELS'" }, []).empty).toBe(
      "This server does not allow PUBSUB CHANNELS: ERR unknown subcommand 'CHANNELS'",
    );
  });

  it('lists the channels without counts when only PUBSUB NUMSUB is refused, and leaves out the patterns', () => {
    const shown = activeChannels(listed(false), []);
    expect(shown.channels.every((each) => each.subscribers === undefined)).toBe(true);
    expect(shown.patterns).toBeUndefined();
  });
});
