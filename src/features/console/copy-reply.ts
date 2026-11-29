/**
 * Feature: console.copy-reply
 *
 * Copies a reply of the output, one of its values, or its command, to the clipboard. The reply is copied whole, also
 * the parts the output has not drawn; a value is copied without its quotes and with its escapes undone, or in
 * hexadecimal when it is not valid UTF-8; the command as the output shows it, its secrets `***`.
 */

/** The bytes of a value in hexadecimal, as `value.format` writes a value that is not text: `00ff41`. */
export function hexText(bytes: Uint8Array): string {
  return [...bytes].map((byte) => byte.toString(16).padStart(2, '0')).join('');
}
