/**
 * The start of the window process: installs the bridge, Tauri's when the page runs in its web view (and turns off the
 * web view's own context menu there), else the test bridge's on the page's own origin (D82); then mirrors the app's
 * state and draws Datardo into the page. The shipped page's policy of content lets it reach nothing but Tauri.
 */
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
// The fonts of the interface and of code, shipped with Datardo (D66); then the tokens that name them.
import '@fontsource-variable/inter';
import '@fontsource-variable/jetbrains-mono';
import './theme/tokens.css';
import './theme/base.css';
import { App } from './app';
import { installHttpBridge } from './bridge/http';
import { installTauriBridge, runsUnderTauri } from './bridge/tauri';
import { connectState } from './state/store';
import { quietTheWebView } from './window/web-view';

if (runsUnderTauri()) {
  installTauriBridge();
  quietTheWebView();
} else {
  installHttpBridge();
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
