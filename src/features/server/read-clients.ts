/**
 * Feature: server.read-clients
 *
 * The clients connected to the server (`CLIENT LIST`), as rows of the Clients section. A field a line does not have is
 * missing, not 0 (`laddr` is given from Redis 6.2, `ssub` and `resp` from 7.0, `lib-name` from 7.2); every field of the
 * line is kept for the inspector island. The client the page reads with, and Datardo's other clients, are marked.
 */
import { type NamedValue } from './types';

/** One client of the server, as a line of `CLIENT LIST` gives it. */
export interface ServerClient {
  /** As the server wrote it: a 64-bit number, kept as text. */
  readonly id: string;
  /** Its address and port: `10.0.0.7:52144`. */
  readonly address?: string;
  /** The server's address it reached (`laddr`, Redis 6.2). */
  readonly localAddress?: string;
  readonly name?: string;
  readonly user?: string;
  readonly database?: number;
  readonly ageSeconds?: number;
  readonly idleSeconds?: number;
  readonly flags?: string;
  /** Its last command, in lower case: `client|list` from Redis 7.0. */
  readonly command?: string;
  readonly channels?: number;
  readonly patterns?: number;
  readonly shardChannels?: number;
  /** The commands queued in a transaction; -1 when none. */
  readonly queued?: number;
  /** `tot-mem`, in bytes (Redis 6.0). */
  readonly memoryBytes?: number;
  /** `omem`: the bytes waiting to be sent to it. */
  readonly outputBytes?: number;
  readonly protocol?: number;
  readonly libraryName?: string;
  readonly libraryVersion?: string;
  /** Every field of the line, in its order, those not known included. */
  readonly fields: readonly NamedValue[];
  /** The client whose `id` `CLIENT ID` answered to this page. */
  readonly own: boolean;
  /** A client whose name starts with `datardo`. */
  readonly datardo: boolean;
}
