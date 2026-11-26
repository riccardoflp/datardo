/**
 * Feature: window.frame
 *
 * The frame of the window on each platform: Datardo draws the whole window and its buttons; only macOS keeps the
 * system's own three buttons, over the top bar.
 */
import type { Platform } from '../../shared/feature';
import { minimumSize } from './placement';

/** The two themes the window is drawn in (`window.theme`, once `system` is resolved). */
export type ThemeInUse = 'dark' | 'light';

/** The height of the top bar, in pixels (Datardo's choice). */
export const topBarHeight = 40;

/** The colors of the frame in each theme: those of the tokens `--color-canvas` and `--color-text`. */
export const frameColors: Readonly<Record<ThemeInUse, { readonly background: string; readonly symbols: string }>> = {
  dark: { background: '#0b0d11', symbols: '#e7e9ee' },
  light: { background: '#e8ebf0', symbols: '#161a21' },
};

/** Who draws the window's buttons. */
export type WindowButtons = 'datardo' | 'none';

/** The options the window is created with, and the room the top bar leaves the system. */
export interface Frame {
  /** The style of title bar: `hiddenInset` on macOS (Tauri's overlay title bar), or none at all (`frame: false`). */
  readonly titleBarStyle: 'hiddenInset' | 'default';
  readonly frame: boolean;
  /** The pixels the top bar leaves free at each end, for the system's buttons (on macOS). */
  readonly room: { readonly left: number; readonly right: number };
  /** Who draws minimize, maximize and close at the right of the top bar. */
  readonly buttons: WindowButtons;
  readonly menuBar: boolean;
  readonly minWidth: number;
  readonly minHeight: number;
  readonly backgroundColor: string;
}

/** The room left for the system's three buttons on macOS (Datardo's choice). */
const macButtonsWidth = 78;

/** The size of each of Datardo's own buttons on Windows and Linux (Datardo's choice). */
export const ownButtonSize = { width: 46, height: topBarHeight } as const;

/**
 * Feature: window.frame
 *
 * The options of the window for a platform and a theme; they depend on nothing else.
 */
export function frame(platform: Platform, theme: ThemeInUse): Frame {
  const colors = frameColors[theme];
  const common = {
    minWidth: minimumSize.width,
    minHeight: minimumSize.height,
    backgroundColor: colors.background,
  };
  switch (platform) {
    case 'macos':
      return {
        ...common,
        titleBarStyle: 'hiddenInset',
        frame: true,
        room: { left: macButtonsWidth, right: 0 },
        buttons: 'none',
        menuBar: true,
      };
    case 'windows':
    case 'linux':
      return {
        ...common,
        titleBarStyle: 'default',
        frame: false,
        room: { left: 0, right: 0 },
        buttons: 'datardo',
        menuBar: false,
      };
  }
}
