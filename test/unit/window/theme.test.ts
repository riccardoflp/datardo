import { describe, expect, it } from 'vitest';
import { themeChoice } from '../../../src/features/window/theme';
import { stateWith } from './context';

describe('window.theme', () => {
  it('with no setting, follows the system', () => {
    expect(themeChoice(stateWith().settings)).toBe('system');
  });

  it('reads a value that is none of the three (blue) as system', () => {
    expect(themeChoice(stateWith({ settings: { 'datardo.window.theme': 'blue' } }).settings)).toBe('system');
  });
});
