import { describe, expect, it } from 'vitest';
import { commands as registeredCommands } from '../../../src/features/commands';
import { commandFor, type Focus, type KeyPress } from '../../../src/features/palette/key-press';
import { isRepeated } from '../../../src/features/palette/run-command';

function press(key: string, more: Partial<KeyPress> = {}): KeyPress {
  return { key, ctrl: false, shift: false, alt: false, meta: false, ...more };
}

const nothingOpen = { dialog: false, goTo: false, registered: registeredCommands };
const anywhere: Focus = { typing: 'none' };
const queryBar: Focus = { typing: 'editor' };

describe('palette.commands', () => {
  it('Ctrl+C in a table copies, as its own feature says, and starts no command of the window', () => {
    expect(commandFor(press('c', { ctrl: true }), anywhere, nothingOpen, 'windows')).toEqual({ kind: 'none' });
  });
});

describe('palette.run-command', () => {
  it('holding Ctrl+W down closes one tab, not all; holding Ctrl+Tab down keeps moving through the tabs', () => {
    expect(isRepeated('tab.close')).toBe(false);
    for (const id of ['tab.activate:next', 'tab.activate:previous', 'nav.back:back', 'nav.back:forward']) {
      expect(isRepeated(id)).toBe(true);
    }
    expect(isRepeated('window.zoom:in') && isRepeated('window.zoom:out')).toBe(true);
  });
});

describe('palette.key-press', () => {
  it('each worked example gives exactly that result', () => {
    const ctrl = { ctrl: true };
    expect(commandFor(press('k', ctrl), { typing: 'none' }, nothingOpen, 'windows')).toEqual({
      kind: 'command',
      command: 'palette.open',
      of: 'window',
    });
    expect(commandFor(press('k', ctrl), anywhere, { ...nothingOpen, goTo: true }, 'windows')).toEqual({
      kind: 'close-go-to',
    });
    expect(commandFor(press('w', ctrl), anywhere, { ...nothingOpen, dialog: true }, 'windows')).toEqual({
      kind: 'none',
    });
    expect(commandFor(press('ArrowLeft', { alt: true }), { typing: 'editor' }, nothingOpen, 'windows')).toMatchObject({
      command: 'nav.back:back',
    });
    expect(commandFor(press('b', ctrl), queryBar, nothingOpen, 'windows')).toMatchObject({
      command: 'nav.toggle-explorer',
    });
    expect(commandFor(press('z', ctrl), queryBar, nothingOpen, 'windows')).toEqual({ kind: 'none' });
    expect(commandFor(press('Delete'), { place: 'tab-strip', typing: 'none' }, nothingOpen, 'windows')).toEqual({
      kind: 'command',
      command: 'tab.close',
      of: 'place',
    });
    expect(commandFor(press('Delete'), queryBar, nothingOpen, 'windows')).toEqual({ kind: 'none' });
    expect(commandFor(press('[', { meta: true }), anywhere, nothingOpen, 'macos')).toMatchObject({
      command: 'nav.back:back',
    });
    expect(commandFor(press('F6'), anywhere, { ...nothingOpen, goTo: true }, 'windows')).toEqual({ kind: 'none' });
  });

  it('Ctrl+Shift+T reopens the last closed tab with the focus in an editor, in a table, in the tree or on the rail', () => {
    for (const focus of [
      { typing: 'editor' },
      { typing: 'none' },
      { place: 'tree', typing: 'none' },
      { place: 'rail', typing: 'none' },
    ] as const) {
      expect(commandFor(press('T', { ctrl: true, shift: true }), focus, nothingOpen, 'windows')).toMatchObject({
        command: 'tab.reopen',
      });
    }
  });

  it('with a form open, no key of the table does anything outside the form', () => {
    for (const key of ['k', 'w', 'b', 'q']) {
      expect(commandFor(press(key, { ctrl: true }), anywhere, { ...nothingOpen, dialog: true }, 'windows')).toEqual({
        kind: 'none',
      });
    }
  });

  it('typing b in the query bar types b; Ctrl+B there hides the explorer', () => {
    expect(commandFor(press('b'), queryBar, nothingOpen, 'windows')).toEqual({ kind: 'none' });
    expect(commandFor(press('b', { ctrl: true }), queryBar, nothingOpen, 'windows')).toMatchObject({
      command: 'nav.toggle-explorer',
    });
  });

  it('on macOS Ctrl+Tab goes to the next tab and Cmd+Tab is left to the system', () => {
    expect(commandFor(press('Tab', { ctrl: true }), anywhere, nothingOpen, 'macos')).toMatchObject({
      command: 'tab.activate:next',
    });
    expect(commandFor(press('Tab', { meta: true }), anywhere, nothingOpen, 'macos')).toEqual({ kind: 'none' });
  });

  it('one key press starts at most one command: + and = are one key, so Ctrl++ and Ctrl+= both zoom in', () => {
    expect(commandFor(press('+', { ctrl: true, shift: true }), anywhere, nothingOpen, 'windows')).toMatchObject({
      command: 'window.zoom:in',
    });
    expect(commandFor(press('=', { ctrl: true }), anywhere, nothingOpen, 'windows')).toMatchObject({
      command: 'window.zoom:in',
    });
  });
});
