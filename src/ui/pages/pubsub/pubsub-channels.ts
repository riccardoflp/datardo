/**
 * The list **Active channels** (`pubsub.channels`): a read the core carries call after call on the connection's
 * ordinary client (D84), `PUBSUB CHANNELS`, then `PUBSUB NUMSUB` with the channels listed, and `PUBSUB NUMPAT`, whose
 * replies come as they are read, under the tab's `channels`. A newer read stops the older; each reply carries the
 * number of its request, and one older than the last request is dropped (rule 5). A refused `PUBSUB CHANNELS` puts the
 * server's message in place of the list; a refused `NUMSUB` or `NUMPAT` leaves out what it would have given.
 */
import type { ChannelsRead, ChannelsState } from '../../../features/pubsub/channels';
import type { ReadDelta } from '../../../shared/bridge';
import { featureId } from '../../../shared/ids';
import { pageTarget } from './pubsub-actions';
import { changePubSubTab, pubsubTabOf } from './pubsub-store';

/** What a call of the read sends: the reply of its command, or the server's message when it refused it. */
type ChannelsReply =
  ChannelsRead | { readonly command: ChannelsRead['command']; readonly sent: number; readonly refused: string };

let sent = 0;

/** The identifier of a tab's read of the list: it starts with the tab's, so that the core drops it when the tab closes. */
function channelsRead(tab: string): string {
  return `${tab}:channels`;
}

/** The list with the reply of one command. */
function withReply(channels: ChannelsState, reply: ChannelsReply): ChannelsState {
  if ('refused' in reply) {
    if (reply.command === 'channels') {
      return { refused: reply.refused };
    }
    const { [reply.command === 'numsub' ? 'counts' : 'patterns']: _left, ...rest } = channels;
    return rest;
  }
  switch (reply.command) {
    case 'channels': {
      // The counts read before stay until the new ones come, so that the list does not flicker.
      const { refused: _refused, counts, ...rest } = channels;
      return { ...rest, ...(reply.names.length === 0 || counts === undefined ? {} : { counts }), names: reply };
    }
    case 'numsub':
      return { ...channels, counts: reply };
    case 'numpat':
      return { ...channels, patterns: reply };
  }
}

/** Keeps the reply of a call, unless a newer request was sent since. */
function applyReply(tab: string, reply: ChannelsReply): void {
  changePubSubTab(tab, (now) =>
    reply.sent === now.channelsSent ? { ...now, channels: withReply(now.channels, reply) } : now,
  );
}

const suffix = ':channels';
let hearing = false;

/** Hears the replies of the reads of the lists, once: each goes to the tab whose list it is. */
function hearReplies(): void {
  if (hearing) {
    return;
  }
  hearing = true;
  window.datardo.onRead((delta: ReadDelta) => {
    if (delta.read.endsWith(suffix) && delta.result !== null && typeof delta.result === 'object') {
      applyReply(delta.read.slice(0, -suffix.length), delta.result as ChannelsReply);
    }
  });
}

/** Reads the list again: when the page opens, with **Refresh**, once the filter settles, and every 5 seconds. */
export async function readChannels(tab: string): Promise<void> {
  const state = pubsubTabOf(tab);
  if (state === undefined) {
    return;
  }
  hearReplies();
  sent += 1;
  const number = sent;
  changePubSubTab(tab, (now) => ({ ...now, channelsSent: number, channelsReadAt: Date.now() }));
  const result = await window.datardo.start({
    feature: featureId('pubsub.channels'),
    target: pageTarget(state.connection),
    place: 'list',
    args: { command: 'channels', filter: state.channelsFilter, sent: number },
    read: channelsRead(tab),
  });
  if (result.kind === 'read' && result.result !== null && typeof result.result === 'object') {
    applyReply(tab, result.result as ChannelsReply);
  } else if (result.kind === 'failed' || result.kind === 'refused') {
    // The read could not run at all (the connection is gone): the list says why, as for a refused command.
    const refused = result.kind === 'failed' ? (result.details ?? result.message) : result.message;
    changePubSubTab(tab, (now) => (now.channelsSent === number ? { ...now, channels: { refused } } : now));
  }
}
