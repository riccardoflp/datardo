import type { Bridge } from '../shared/bridge';

declare global {
  interface Window {
    /** The bridge to the main process (src/preload), or to the Rust core on Tauri (src/ui/bridge/tauri.ts). */
    readonly datardo: Bridge;
  }
}

export {};
