/**
 * The start of the window process: installs the bridge when the page runs on Tauri (Electron's preload installs its
 * own) and turns off the web view's own context menu there, mirrors the app's state, then draws Datardo into the page.
 */
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
// The fonts of the interface and of code, shipped with Datardo (D66); then the tokens that name them.
import '@fontsource-variable/inter';
import '@fontsource-variable/jetbrains-mono';
import './theme/tokens.css';
import './theme/base.css';
import { App } from './app';
import { installTauriBridge, runsUnderTauri } from './bridge/tauri';
import { connectState } from './state/store';
import { quietTheWebView } from './window/web-view';

if (runsUnderTauri()) {
  installTauriBridge();
  quietTheWebView();
}
const root = document.getElementById('root');
if (root === null) {
  throw new Error('The page of the window has no root element.');
}
void connectState();
createRoot(root).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
