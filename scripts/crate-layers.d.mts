/** The declarations of scripts/crate-layers.mjs, for the tests that try its checks. */
export declare const allowedCrates: readonly string[];
export declare const layers: Readonly<Record<string, readonly string[]>>;
export declare const ownedCrates: Readonly<Record<string, readonly string[]>>;
export declare const pureCrates: readonly string[];
export declare function readMetadata(root: string): unknown;
export declare function crateLayerProblems(metadata: unknown): string[];
