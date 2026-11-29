/**
 * Feature: table.arrange-columns
 *
 * Changes the layout of the columns of a collection and remembers it: hide, show, move, pin, resize, reset.
 */

/** A change of the layout. */
export type LayoutChange =
  | { readonly kind: 'hide'; readonly key: string }
  | { readonly kind: 'show'; readonly key: string }
  | { readonly kind: 'show-all' }
  | { readonly kind: 'pin'; readonly key: string }
  | { readonly kind: 'unpin'; readonly key: string }
  | { readonly kind: 'move'; readonly source: string; readonly target: string; readonly after: boolean }
  | { readonly kind: 'move-left'; readonly key: string }
  | { readonly kind: 'move-right'; readonly key: string }
  | { readonly kind: 'resize'; readonly key: string; readonly width: number }
  | { readonly kind: 'reset-width'; readonly key: string }
  | { readonly kind: 'reset' };

/** The top-level column a column belongs to: `address` for `address.city`. */
export function topOf(key: string): string {
  return key.split('.')[0] ?? key;
}
