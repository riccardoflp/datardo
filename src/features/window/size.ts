/**
 * Feature: window.size
 *
 * Minimize, maximize and restore the window, for whoever uses the keyboard or Datardo's own buttons on Linux.
 */
import type { WindowState } from '../../shared/state/window';

/** The three variants of the command. */
export type SizeVariant = 'minimize' | 'maximize' | 'restore';

/** **Maximize window** while neither maximized nor in full screen, **Restore window** while maximized, **Minimize** always. */
export function isSizeOffered(window: WindowState, variant: SizeVariant): boolean {
  switch (variant) {
    case 'minimize':
      return true;
    case 'maximize':
      return !window.maximized && !window.fullScreen;
    case 'restore':
      return window.maximized;
  }
}
