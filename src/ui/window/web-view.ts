/**
 * What the system's web view does on its own under Tauri that Electron's window never did, turned off: its own context
 * menu (**Back**, **Reload**, **Inspect Element**) wherever Datardo shows none, and the browser's keys that reload the
 * page, print it, search it or go back, which would lose the window's state. Datardo's own menus and keys are
 * untouched: they are handled before, and only the default of what is left is prevented.
 */

/** Whether a key press is one of the browser's own that Datardo's window has no use for. */
export function isBrowserKey(event: Pick<KeyboardEvent, 'key' | 'ctrlKey' | 'metaKey' | 'altKey'>): boolean {
  const command = event.ctrlKey || event.metaKey;
  if (event.key === 'F5' || event.key === 'BrowserBack' || event.key === 'BrowserForward') {
    return true;
  }
  if (event.altKey && !command && (event.key === 'ArrowLeft' || event.key === 'ArrowRight')) {
    return true;
  }
  return command && !event.altKey && ['r', 'p', 'f', 'g'].includes(event.key.toLowerCase());
}

/** Turns off the web view's own context menu, once, before the app draws. */
export function quietTheWebView(): void {
  window.addEventListener('contextmenu', (event) => {
    event.preventDefault();
  });
}
