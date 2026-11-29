/**
 * Feature: window.full-screen
 *
 * Gives the window the whole display, without the taskbar or the Dock, and gives back what it had when it leaves.
 */
import type { WindowState } from '../../shared/state/window';
import { windowText } from './text';

/** The title of the command now: **Enter full screen**, or **Exit full screen** while in it. */
export function fullScreenTitle(window: WindowState): string {
  return window.fullScreen ? windowText.exitFullScreen : windowText.enterFullScreen;
}
