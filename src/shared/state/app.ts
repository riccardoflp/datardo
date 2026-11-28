/**
 * The part of the app's state that says which Datardo runs, where, and on what: set once at start by the main process.
 */
import type { Platform } from '../feature';

/** A program Datardo runs on, by its name and version: `Tauri` `2.12.7`, `WebKitGTK` `2.48.3`. */
export interface RuntimePart {
  readonly name: string;
  /** Empty when the program does not say it. */
  readonly version: string;
}

/**
 * What Datardo runs on, as About names it: the application's framework (Tauri), and the system's web view that draws
 * the window (WebView2 on Windows, WKWebView on macOS, WebKitGTK on Linux).
 */
export interface Runtime {
  readonly shell: RuntimePart;
  readonly webView: RuntimePart;
}

/** Which Datardo runs, on which system, and where its data is. */
export interface AppInfoState {
  readonly version: string;
  readonly platform: Platform;
  /** The system and its architecture as About shows them: `Windows 11 x64`. */
  readonly system: string;
  readonly runtime: Runtime;
  /** The data folder in use (data.md). */
  readonly dataFolder: string;
  /**
   * The identifiers of the features the runner can start, in order: the window draws a control only when the feature
   * it starts is one of them.
   */
  readonly features: readonly string[];
}

/** The events of this part of the state. */
export type AppInfoEvent = { readonly slice: 'app'; readonly type: 'started'; readonly info: AppInfoState };

/** Before the main process has said anything. */
export const initialAppInfo: AppInfoState = {
  version: '0.0.0',
  platform: 'windows',
  system: '',
  runtime: { shell: { name: '', version: '' }, webView: { name: '', version: '' } },
  dataFolder: '',
  features: [],
};

/** Changes this part of the state. */
export function reduceAppInfo(_state: AppInfoState, event: AppInfoEvent): AppInfoState {
  return event.info;
}
