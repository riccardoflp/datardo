/**
 * Feature: user.signed-in
 *
 * The line of the page that says who the connection is signed in as, from what the core read
 * (`core/features/src/user/signed_in.rs`), or why it is not known.
 */
import { text } from './text';
import { roleKey, userKey, type SignedInUser } from './types';

/** What the read gave: who the connection is signed in as, or the server's message when it failed. */
export type SignedInRead =
  { readonly kind: 'read'; readonly signedIn: SignedInUser } | { readonly kind: 'failed'; readonly message: string };

/**
 * The line of the page: *Connected as app@admin · roles readWrite@shop*, *Connected without signing in: …*, or
 * *Signed-in user unknown: <the server's message>*.
 */
export function signedInText(read: SignedInRead): string {
  if (read.kind === 'failed') {
    return text.signedIn.unknown(read.message);
  }
  if (read.signedIn.users.length === 0) {
    return text.signedIn.anonymous;
  }
  return text.signedIn.as(read.signedIn.users.map(userKey).join(', '), read.signedIn.roles.map(roleKey).join(', '));
}
