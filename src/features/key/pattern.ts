/**
 * Feature: key.pattern
 *
 * Turns the text of the pattern field, or a namespace, into the pattern `SCAN … MATCH` receives, so that a plain word
 * finds the keys that contain it.
 */

/** What the pattern is made from: the text typed, or a namespace with its separator (`orders:`). */
export type PatternInput =
  { readonly kind: 'typed'; readonly text: string } | { readonly kind: 'namespace'; readonly namespace: string };

/** The pattern sent, and whether the text was plain (a word, not a glob). */
export interface KeyPattern {
  readonly pattern: string;
  readonly plain: boolean;
}

/** The pattern of every key. */
export const everyKey = '*';

/** A namespace's name with `\` before each `*`, `?`, `[`, `]` and `\`, so that `MATCH` reads it as itself. */
export function escapedForMatch(name: string): string {
  return name.replace(/[*?[\]\\]/gu, (character) => `\\${character}`);
}

/** Whether a text is a glob: it holds `*`, `?`, `[` or `\`. */
export function isGlob(typed: string): boolean {
  return /[*?[\\]/u.test(typed);
}

/**
 * Feature: key.pattern — the pattern: a namespace gives its escaped name and `*`; an empty text `*`; a glob as it is;
 * any other text `*<text>*`, plain. Nothing is trimmed and no letter changes case.
 */
export function pattern(input: PatternInput): KeyPattern {
  if (input.kind === 'namespace') {
    return { pattern: `${escapedForMatch(input.namespace)}*`, plain: false };
  }
  if (input.text === '') {
    return { pattern: everyKey, plain: false };
  }
  return isGlob(input.text) ? { pattern: input.text, plain: false } : { pattern: `*${input.text}*`, plain: true };
}
