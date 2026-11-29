/**
 * A part of a section that was read, or that failed with the server's message and its error code when it has one.
 * Each part of a section reads its own requests, so a part that fails leaves the others as they are (`monitor.show`,
 * "States").
 */

/** What a failed request left: the server's message, without secrets, and its code. */
export interface Failure {
  readonly message: string;
  readonly code?: number;
}

/** What a part of a page read: its value, or the failure of its request. */
export type PartRead<T> =
  { readonly kind: 'read'; readonly value: T } | { readonly kind: 'failed'; readonly failure: Failure };

/** A part whose request failed. */
export function failedPart<T>(failure: Failure): PartRead<T> {
  return { kind: 'failed', failure };
}

/** The value of a part, when it was read. */
export function valueOfPart<T>(part: PartRead<T> | undefined): T | undefined {
  return part?.kind === 'read' ? part.value : undefined;
}

/** The codes of a server that does not allow a command: an Atlas tier, a command not supported, one not found. */
const notAllowedCodes = new Set([8000, 115, 59]);

/** The code of a command that needs a role the user does not have (`Unauthorized`). */
const unauthorizedCode = 13;

/** Why a command could not be read, as the page says it (`monitor.show`, "A command the server does not allow"). */
export type RefusalKind = 'needs-role' | 'not-allowed' | 'other';

/** The kind of a failure: a missing role, a command the server does not allow, or another error. */
export function refusalKindOf(failure: Failure): RefusalKind {
  if (failure.code === unauthorizedCode) {
    return 'needs-role';
  }
  return failure.code !== undefined && notAllowedCodes.has(failure.code) ? 'not-allowed' : 'other';
}
