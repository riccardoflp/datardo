/**
 * Feature: value.copy — puts a value, or the selected items of it, on the clipboard: as it reads, in hexadecimal, as
 * rows of cells, or as the Redis command that would write it. Items are copied as they were read; a string that is
 * not whole is read to its end first.
 */

/** How the clipboard is filled: **Copy** (a value), **As hexadecimal**, **Copy as command**, or **Copy** on rows. */
export type CopyAs = 'value' | 'hex' | 'command' | 'rows';
