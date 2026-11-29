/**
 * What the features of the MCP area share in the window: the settings the area reads and the address of the server
 * the AI clients are given. The core declares the tools and carries out their calls (`core/features/src/mcp`).
 */

/** The settings the area reads, as numbers and switches. */
export interface McpSettings {
  readonly enabled: boolean;
  readonly port: number;
  readonly readData: boolean;
}

/** The path of the server. */
const mcpPath = '/mcp';

/** The address the AI clients are given: `http://127.0.0.1:37018/mcp`. */
export function serverUrl(port: number): string {
  return `http://127.0.0.1:${String(port)}${mcpPath}`;
}
