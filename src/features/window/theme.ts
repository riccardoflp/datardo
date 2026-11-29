/**
 * Feature: window.theme
 *
 * The colors of the window: dark, light, or as the system.
 */
import type { SettingsState } from '../../shared/state/settings';
import { setting } from '../settings/read';

/** The three choices of the setting `datardo.window.theme`. */
export type ThemeChoice = 'system' | 'dark' | 'light';

/** The name of each choice, as the menus and the steps write it. */
export const themeNames: Readonly<Record<ThemeChoice, string>> = {
  system: 'Follow the system',
  dark: 'Dark',
  light: 'Light',
};

/** The choice in use: the setting, read as `system` when it is none of the three. */
export function themeChoice(settings: SettingsState): ThemeChoice {
  return setting(settings, 'datardo.window.theme');
}
