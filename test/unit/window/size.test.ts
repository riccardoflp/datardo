import { describe, expect, it } from 'vitest';
import { isSizeOffered } from '../../../src/features/window/size';
import { stateWith } from './context';

describe('window.size', () => {
  it('while the window is maximized, Go to lists Restore window and not Maximize window', () => {
    const maximized = stateWith({ window: { maximized: true } }).window;
    expect(isSizeOffered(maximized, 'restore')).toBe(true);
    expect(isSizeOffered(maximized, 'maximize')).toBe(false);
    expect(isSizeOffered(maximized, 'minimize')).toBe(true);
  });

  it('does not offer Maximize window in full screen', () => {
    expect(isSizeOffered(stateWith({ window: { fullScreen: true } }).window, 'maximize')).toBe(false);
  });
});
