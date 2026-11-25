import { resolve } from 'node:path';
import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

/**
 * The window alone, for the Tauri application (D75): `src/ui` built into `out/window`, which `core/app/tauri.conf.json`
 * serves, or served on a fixed port while `npm run tauri:dev` runs. The Electron build keeps electron.vite.config.ts.
 */
export default defineConfig({
  root: resolve('src/ui'),
  plugins: [react()],
  // Tauri prints its own lines in the same terminal.
  clearScreen: false,
  server: { port: 5173, strictPort: true },
  build: {
    outDir: resolve('out/window'),
    emptyOutDir: true,
    rolldownOptions: { input: { index: resolve('src/ui/index.html') } },
  },
});
