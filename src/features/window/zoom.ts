/**
 * Feature: window.zoom
 *
 * Makes everything in the window larger or smaller: zoom in, zoom out, reset the zoom.
 */
import type { SettingsState } from '../../shared/state/settings';
import { setting } from '../settings/read';

/** The three variants of the command. */
export type ZoomVariant = 'in' | 'out' | 'reset';

/** The steps of the zoom, in percent (Datardo's choice: Chromium's own steps). */
export const zoomSteps: readonly number[] = [50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200];

/** The zoom that is neither in nor out. */
export const zoomReset = 100;

/** The zoom in use, in percent: the setting, brought within 50 and 200. */
export function zoomInUse(settings: SettingsState): number {
  return setting(settings, 'datardo.window.zoom');
}

/** The zoom a variant gives from `value`, or the same value at a limit. */
export function nextZoom(value: number, variant: ZoomVariant): number {
  switch (variant) {
    case 'in':
      return zoomSteps.find((step) => step > value) ?? value;
    case 'out':
      return [...zoomSteps].reverse().find((step) => step < value) ?? value;
    case 'reset':
      return zoomReset;
  }
}

/** Whether a variant is offered at this zoom: **Zoom in** under 200%, **Zoom out** over 50%, **Reset** off 100%. */
export function isZoomOffered(value: number, variant: ZoomVariant): boolean {
  return nextZoom(value, variant) !== value;
}
