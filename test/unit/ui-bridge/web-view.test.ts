import { describe, expect, it } from 'vitest';
import { isBrowserKey } from '../../../src/ui/window/web-view';

const press = (key: string, keys: { ctrl?: boolean; meta?: boolean; alt?: boolean } = {}) => ({
  key,
  ctrlKey: keys.ctrl ?? false,
  metaKey: keys.meta ?? false,
  altKey: keys.alt ?? false,
});

describe('the web view under Tauri', () => {
  it("takes away the browser's keys that reload, print, find or go back", () => {
    expect(isBrowserKey(press('F5'))).toBe(true);
    expect(isBrowserKey(press('r', { ctrl: true }))).toBe(true);
    expect(isBrowserKey(press('R', { ctrl: true }))).toBe(true);
    expect(isBrowserKey(press('p', { meta: true }))).toBe(true);
    expect(isBrowserKey(press('f', { ctrl: true }))).toBe(true);
    expect(isBrowserKey(press('ArrowLeft', { alt: true }))).toBe(true);
    expect(isBrowserKey(press('BrowserBack'))).toBe(true);
  });

  it('leaves typing, editing and the other keys as they are', () => {
    expect(isBrowserKey(press('r'))).toBe(false);
    expect(isBrowserKey(press('c', { ctrl: true }))).toBe(false);
    expect(isBrowserKey(press('k', { ctrl: true }))).toBe(false);
    expect(isBrowserKey(press('ArrowLeft'))).toBe(false);
    expect(isBrowserKey(press('ArrowLeft', { ctrl: true }))).toBe(false);
    expect(isBrowserKey(press('f', { ctrl: true, alt: true }))).toBe(false);
  });
});
