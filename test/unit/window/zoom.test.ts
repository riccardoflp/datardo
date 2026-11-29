import { describe, expect, it } from 'vitest';
import { isWindowCommandOffered } from '../../../src/features/window/app-menu';
import { stateWith } from './context';

describe('window.zoom', () => {
  it('at 200%, Go to does not offer Zoom in', () => {
    const state = stateWith({ settings: { 'datardo.window.zoom': 200 } });
    expect(isWindowCommandOffered(state, 'window.zoom:in')).toBe(false);
    expect(isWindowCommandOffered(state, 'window.zoom:out')).toBe(true);
  });

  it('offers Reset zoom at any value but 100%, and Zoom out over 50% only', () => {
    expect(isWindowCommandOffered(stateWith(), 'window.zoom:reset')).toBe(false);
    const atFifty = stateWith({ settings: { 'datardo.window.zoom': 50 } });
    expect(isWindowCommandOffered(atFifty, 'window.zoom:out')).toBe(false);
  });
});
