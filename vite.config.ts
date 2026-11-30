import { realpathSync } from 'node:fs';
import { resolve } from 'node:path';
import { defineConfig, searchForWorkspaceRoot } from 'vite';
import react from '@vitejs/plugin-react';

/**
 * The folders the development server may serve: the repository, as Vite allows by default, and the real folder of
 * `node_modules`, where the fonts and the icons are. A worktree whose `node_modules` is a link to another checkout's
 * would otherwise be refused them, since Vite checks the path a link leads to; nothing outside that folder is added.
 */
function servedFolders(): string[] {
  return [searchForWorkspaceRoot(process.cwd()), realpathSync(resolve('node_modules'))];
}

/**
 * The window alone, for the Tauri application (D75): `src/ui` built into `out/window`, which `core/app/tauri.conf.json`
 * serves, or served on a fixed port while `npm run tauri:dev` runs.
 */
export default defineConfig({
  root: resolve('src/ui'),
  plugins: [react()],
  // Tauri prints its own lines in the same terminal.
  clearScreen: false,
  server: { port: 5173, strictPort: true, fs: { allow: servedFolders() } },
  build: {
    outDir: resolve('out/window'),
    emptyOutDir: true,
    // The page of the kit (M45) is built beside the window's, for the screenshot test of test/ui/components.
    rolldownOptions: { input: { index: resolve('src/ui/index.html'), kit: resolve('src/ui/kit.html') } },
  },
});
