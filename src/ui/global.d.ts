import type { Bridge } from '../shared/bridge';

declare global {
  interface Window {
    /** The bridge to the Rust core: over Tauri (src/ui/bridge/tauri.ts), or the test bridge's (src/ui/bridge/http.ts). */
    readonly datardo: Bridge;
  }
}

export {};
