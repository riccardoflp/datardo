// Runs a TypeScript file of the repository with Vite's SSR loader: node run-ts.mjs <root> <file> [args...]
import { createRequire } from 'node:module';
import { pathToFileURL } from 'node:url';

const [root, file] = process.argv.slice(2);
const require = createRequire(`${root}/package.json`);
const vitePath = require.resolve('vite');
const { createServer } = await import(pathToFileURL(vitePath).href);
const server = await createServer({
  root,
  configFile: false,
  logLevel: 'error',
  server: { middlewareMode: true, hmr: false, ws: false },
  optimizeDeps: { noDiscovery: true, include: [] },
  appType: 'custom',
});
try {
  await server.ssrLoadModule(file);
} finally {
  await server.close();
}
