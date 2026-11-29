/**
 * Feature: pubsub.copy
 *
 * Copies the selected messages, or one part of a message, to the clipboard, one per line, the oldest first: the
 * message (its text, or its bytes in hexadecimal when it is not valid UTF-8), the channel, the message as a record of
 * JSON Lines, or a `PUBLISH` command the console reads back to the same bytes. Nothing is sent to the server.
 */
import { quotedString } from '../console/reply';
import { textOf } from './types';

/** Whether a word of a command line must be written in double quotes for `console.parse-line` to read it back. */
function needsQuotes(bytes: Uint8Array): boolean {
  const decoded = textOf(bytes);
  return decoded === undefined || decoded === '' || /[\s"'\\\p{Cc}]/u.test(decoded);
}

/** A word of a command line: as it is, or as `console.reply` writes a string, when it needs quotes. */
export function commandWord(bytes: Uint8Array): string {
  return needsQuotes(bytes) ? quotedString(bytes) : (textOf(bytes) ?? '');
}
