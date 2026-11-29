/**
 * M45, D88: what a key does to the kit's select (`src/ui/components/select-keys.ts`), as the select-only combobox of
 * the WAI-ARIA Authoring Practices says.
 */
import { describe, expect, it } from 'vitest';
import { findTyped, selectKey, stepTo, type SelectKeyInput } from '../../../src/ui/components/select-keys';

const entries = ['None', 'Red', 'Green', 'Gray', 'Blue', 'Custom color…'].map((label) => ({
  label,
  disabled: label === 'Gray',
}));

function press(key: string, given: Partial<SelectKeyInput> = {}): ReturnType<typeof selectKey> {
  return selectKey({ key, altKey: false, open: false, active: -1, chosen: 2, entries, typed: '', ...given });
}

describe('the select of the kit', () => {
  it('opens on the chosen entry with an arrow, Enter or Space, and on the first or last with Home or End', () => {
    for (const key of ['ArrowDown', 'ArrowUp', 'Enter', ' ']) {
      expect(press(key).step).toEqual({ kind: 'open', active: 2 });
    }
    expect(press('Home').step).toEqual({ kind: 'open', active: 0 });
    expect(press('End').step).toEqual({ kind: 'open', active: 5 });
    expect(press('Tab')).toEqual({ step: { kind: 'none' }, typed: '', handled: false });
  });

  it('moves over the disabled entries and stops at the ends', () => {
    expect(press('ArrowDown', { open: true, active: 2 }).step).toEqual({ kind: 'move', active: 4 });
    expect(press('ArrowUp', { open: true, active: 0 }).step).toEqual({ kind: 'move', active: 0 });
    expect(press('PageDown', { open: true, active: 0 }).step).toEqual({ kind: 'move', active: 5 });
    expect(stepTo(entries, 4, -1)).toBe(2);
  });

  it('chooses with Enter, Space, Tab and Alt+Up; Tab still moves the focus on; Esc closes', () => {
    expect(press('Enter', { open: true, active: 4 }).step).toEqual({ kind: 'choose', index: 4 });
    expect(press(' ', { open: true, active: 4 }).step).toEqual({ kind: 'choose', index: 4 });
    expect(press('ArrowUp', { open: true, active: 1, altKey: true }).step).toEqual({ kind: 'choose', index: 1 });
    expect(press('Tab', { open: true, active: 1 })).toEqual({
      step: { kind: 'choose', index: 1 },
      typed: '',
      handled: false,
    });
    expect(press('Escape', { open: true, active: 1 }).step).toEqual({ kind: 'close' });
  });

  it('finds by what is typed, the same letter going through the entries that start with it', () => {
    expect(press('b').step).toEqual({ kind: 'open', active: 4 });
    expect(press('u', { open: true, active: 4, typed: 'b' })).toEqual({
      step: { kind: 'move', active: 4 },
      typed: 'bu',
      handled: true,
    });
    expect(findTyped(entries, 'c', 0)).toBe(5);
    expect(findTyped(entries, 'r', 1)).toBe(1);
    expect(findTyped(entries, 'gg', 2)).toBe(2);
    expect(findTyped(entries, 'zz', 2)).toBe(-1);
    // A space while typing is part of the name, not a choice.
    expect(press(' ', { open: true, active: 5, typed: 'custom' }).step).toEqual({ kind: 'move', active: 5 });
  });
});
