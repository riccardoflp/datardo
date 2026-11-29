/**
 * Feature: connection.color-presets — the eleven colors offered wherever something is colored, a color of the user's
 * own as `#rrggbb`, how a color read from a text is told, and the preset nearest to a custom color, which a Compass
 * file needs. A preset is drawn with its token of the theme in use, `--color-connection-<name>`; a custom color as it
 * is, in both themes.
 */
import { isPresetColor, presetColors, type ConnectionColor } from '../../shared/color';

export { presetColors };

/** Feature: connection.color-presets — the name a color is shown with: **Pink**, or a custom color as it is kept. */
export function colorLabel(color: ConnectionColor): string {
  return isPresetColor(color) ? `${color.charAt(0).toUpperCase()}${color.slice(1)}` : color;
}
