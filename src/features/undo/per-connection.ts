/**
 * Feature: undo.per-connection — turns the undo history off for one connection, for example one whose bulk writes are
 * too large to keep, and back on. The window keeps which variant a connection offers and its title; the core runs it
 * (`core/features/src/undo/per_connection.rs`).
 */
import type { ConnectionView } from '../../shared/connection';
import { connectionText } from './text';

/** The two variants: **Stop keeping undo history** and **Keep undo history**. */
export type KeepVariant = 'stop' | 'keep';

/** Whether a variant is offered on a connection: **Stop…** on one that keeps it, **Keep…** on one that doesn't. */
export function isVariantOffered(connection: ConnectionView, variant: KeepVariant): boolean {
  return !connection.readOnly && connection.keepsUndo === (variant === 'stop');
}

/** The title of a variant, as the menus and Go to show it. */
export function variantTitle(variant: KeepVariant): string {
  return variant === 'stop' ? connectionText.stop : connectionText.keep;
}
