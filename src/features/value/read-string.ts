/**
 * Feature: value.read-string — what the window draws a string with: the bytes loaded, whether they are whole, whether
 * the editor can be typed in, and the note under it. The core reads the parts (`core/features/src/value/read_string.rs`,
 * D84) and sends the window the bytes of each.
 */
import { readText } from './text';
import { withoutCutCharacter } from './types';

/** A part of a large string is 1,048,576 bytes (Datardo's choice); a string up to that is read with `GET`. */
export const partSize = 1_048_576;

/** Strings of up to 16,777,216 bytes can be loaded whole and edited (Datardo's choice). */
export const editLimit = 16_777_216;

/**
 * A part of a string as `value.read-string:part` reads it (and as each part of `value.read-string` carries it): the
 * length now, where the part starts, its bytes, and whether the length changed.
 */
export interface StringPart {
  readonly length: number;
  readonly offset: number;
  readonly bytes?: Uint8Array;
  /** The length is no longer the one read first: the value is read again from the start. */
  readonly changed: boolean;
}

/** A string as loaded so far. */
export interface StringLoad {
  readonly length: number;
  readonly loaded: Uint8Array;
}

/** Whether every byte is loaded. */
export function isWhole(load: StringLoad): boolean {
  return load.loaded.length >= load.length;
}

/** Whether **Load the whole value** is offered: up to 16 MB. */
export function canLoadWhole(load: StringLoad): boolean {
  return !isWhole(load) && load.length <= editLimit;
}

/** Whether the editor can be typed in: the value is whole and at most 16 MB. */
export function isEditable(load: StringLoad): boolean {
  return isWhole(load) && load.length <= editLimit;
}

/** The bytes the format is decided on: without the bytes of a character that the end of a part cuts. */
export function bytesShown(load: StringLoad): Uint8Array {
  return isWhole(load) ? load.loaded : withoutCutCharacter(load.loaded);
}

/** A size as the notes write it: `1 MB`, `12.4 MB`, `4 KB`, `512 bytes`. */
export function sizeText(bytes: number): string {
  const units: readonly (readonly [number, string])[] = [
    [1_073_741_824, 'GB'],
    [1_048_576, 'MB'],
    [1024, 'KB'],
  ];
  const unit = units.find(([size]) => bytes >= size);
  if (unit === undefined) {
    return `${String(bytes)} bytes`;
  }
  const value = Math.round((bytes / unit[0]) * 10) / 10;
  return `${String(value)} ${unit[1]}`;
}

/** What the view says under the value: how much is shown, and why it cannot be edited; nothing for a whole value. */
export function stringNote(load: StringLoad, form: 'full' | 'compact'): string | undefined {
  if (form === 'compact') {
    return isWhole(load) ? undefined : readText.firstOfCompact(sizeText(load.loaded.length), sizeText(load.length));
  }
  if (load.length > editLimit) {
    return readText.tooLargeToEdit(sizeText(load.length));
  }
  return isWhole(load) ? undefined : readText.firstPartOf(sizeText(load.loaded.length), sizeText(load.length));
}
