/**
 * The page of the kit (M45, D90): every control of `src/ui/components` in every state it can be drawn in at rest, in
 * the theme of the window's color scheme, for the screenshot test of `test/ui/components/kit.spec.ts` and for the
 * author to set beside the board *Kit A* of the sketches. It reaches nothing of the core.
 */
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import '@fontsource-variable/inter';
import '@fontsource-variable/jetbrains-mono';
import '@vscode/codicons/dist/codicon.css';
import '../theme/tokens.css';
import '../theme/base.css';
import { KitPage } from './kit-page';

const root = document.getElementById('root');
if (root === null) {
  throw new Error('The page of the kit has no root element.');
}
createRoot(root).render(
  <StrictMode>
    <KitPage />
  </StrictMode>,
);
