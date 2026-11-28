/**
 * Feature: pubsub.channels
 *
 * What the window keeps and draws of the list **Active channels**: the core reads its three commands call after call
 * (`core/features/src/pubsub/channels.rs`, D84) and sends each reply as it comes; the window reads it again 300 ms
 * after the last key in the list's filter and every 5 seconds, and draws the list from what it kept (rules 1 to 4).
 */
import { text } from './text';
import type { Subscription } from './types';
import { nameText, sameBytes } from './types';

/** The list is read again this long after the last key typed in its filter, in milliseconds (Datardo's choice). */
export const filterWaitMs = 300;

/** The list is read again this often while the tab is active and the window visible, in milliseconds (Datardo's choice). */
export const refreshEveryMs = 5000;

/** What a call of the read gives back, with the number of its request. */
export type ChannelsRead =
  | {
      readonly command: 'channels';
      readonly sent: number;
      readonly names: readonly Uint8Array[];
      readonly total: number;
    }
  | { readonly command: 'numsub'; readonly sent: number; readonly counts: readonly (readonly [Uint8Array, number])[] }
  | { readonly command: 'numpat'; readonly sent: number; readonly patterns: number };

/** Whether the list is read again now: the tab is active, the window visible, and the last read 5 seconds old. */
export function isReadDue(tabActive: boolean, windowVisible: boolean, lastReadAt: number, now: number): boolean {
  return tabActive && windowVisible && now - lastReadAt >= refreshEveryMs;
}

/** What the list shows when a command cannot run: a user that may not run it, or a server that does not allow it. */
export function channelsProblem(message: string): string {
  if (message.startsWith('NOPERM')) {
    return text.channels.notAllowed(message);
  }
  return message.startsWith('ERR unknown command') || message.startsWith('ERR unknown subcommand')
    ? text.channels.unknown(message)
    : message;
}

/** One active channel of the list. */
export interface ActiveChannel {
  readonly name: Uint8Array;
  readonly text: string;
  /** The clients subscribed to it by name; absent while unknown or when `PUBSUB NUMSUB` was refused. */
  readonly subscribers?: number;
  /** *(this page too)*, when this page is subscribed to it by name. */
  readonly thisPage?: string;
}

/** What the list **Active channels** shows. */
export interface ActiveChannels {
  readonly channels: readonly ActiveChannel[];
  /** *200 of 12,400 channels*, when there are more. */
  readonly more?: string;
  /** *3 patterns subscribed on the server*, unless `PUBSUB NUMPAT` was refused. */
  readonly patterns?: string;
  /** *No active channels…*, or what the list shows in place of the channels when `PUBSUB CHANNELS` was refused. */
  readonly empty?: string;
}

/** What was read, as the page keeps it: each part absent until read, or the message of the server that refused it. */
export interface ChannelsState {
  readonly names?: Extract<ChannelsRead, { command: 'channels' }>;
  readonly counts?: Extract<ChannelsRead, { command: 'numsub' }>;
  readonly patterns?: Extract<ChannelsRead, { command: 'numpat' }>;
  /** The server's message when `PUBSUB CHANNELS` was refused. */
  readonly refused?: string;
}

function countOf(state: ChannelsState, name: Uint8Array): number | undefined {
  return state.counts?.counts.find(([each]) => sameBytes(each, name))?.[1];
}

/** The list from what was read and the page's subscriptions (rules 1 to 4). */
export function activeChannels(state: ChannelsState, subscriptions: readonly Subscription[]): ActiveChannels {
  if (state.refused !== undefined) {
    return { channels: [], empty: channelsProblem(state.refused) };
  }
  const read = state.names;
  const patterns = state.patterns === undefined ? {} : { patterns: text.channels.patterns(state.patterns.patterns) };
  if (read === undefined || read.total === 0) {
    return { channels: [], ...(read === undefined ? {} : { empty: text.channels.none }), ...patterns };
  }
  const channels = read.names.map((name): ActiveChannel => {
    const subscribers = countOf(state, name);
    const ours = subscriptions.some((each) => each.kind === 'channel' && sameBytes(each.name, name));
    return {
      name,
      text: nameText(name),
      ...(subscribers === undefined ? {} : { subscribers }),
      ...(ours ? { thisPage: text.channels.thisPage } : {}),
    };
  });
  const more = read.total > read.names.length ? { more: text.channels.more(read.names.length, read.total) } : {};
  return { channels, ...more, ...patterns };
}
