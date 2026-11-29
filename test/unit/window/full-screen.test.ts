import { describe, expect, it } from 'vitest';
import { fullScreenTitle } from '../../../src/features/window/full-screen';
import { stateWith } from './context';

describe('window.full-screen', () => {
  it('is listed as Enter full screen, or Exit full screen while in it', () => {
    expect(fullScreenTitle(stateWith().window)).toBe('Enter full screen');
    expect(fullScreenTitle(stateWith({ window: { fullScreen: true } }).window)).toBe('Exit full screen');
  });
});
