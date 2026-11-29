/**
 * Feature: watch.stream
 *
 * What the window gives the core to open the change stream of a page: what is watched, the text of **Filter**, the
 * options of the page and the resume token to go on after. The core opens the stream, keeps it open and turns each
 * batch into the change events of the list (`core/features/src/watch/stream.rs`).
 */
import type { Json } from '../../shared/engine-request';
import { isVersionAtLeast } from '../connection/server-info';
import type { WatchPage } from './page/state';
import type { Watched } from './types';

/** What the stream is opened with, as JSON. */
export interface StreamArgs extends Watched {
  /** The tab of the page. */
  readonly tab: string;
  readonly filter: string;
  readonly fullDocument: boolean;
  /** The version of the server, when known. */
  readonly serverVersion?: string;
  /** The resume token to go on after (`watch.resume`), or to start after an `invalidate`. */
  readonly resumeAfter?: Json;
  readonly startAfter?: Json;
  /** The number of the next change event of the page. */
  readonly nextNumber: number;
  /** For the core's reading of a batch (`stream.rs`): when it was received, in milliseconds since 1970. */
  readonly receivedAt?: number;
}

/** The arguments of the stream of a page, from now, or after a resume token (`watch.resume`). */
export function streamArgs(tab: string, page: WatchPage, from: 'now' | 'last' = 'now'): StreamArgs {
  const token = from === 'last' ? page.resumeToken : undefined;
  const after =
    token === undefined ? {} : page.afterInvalidate === true ? { startAfter: token } : { resumeAfter: token };
  return {
    tab,
    ...page.watched,
    filter: page.filter,
    fullDocument: page.fullDocument,
    nextNumber: page.nextNumber,
    ...after,
  };
}

/** Whether the server asks for the document before: from MongoDB 6.0. */
export function asksBefore(version: string): boolean {
  return isVersionAtLeast(version, [6, 0]);
}
