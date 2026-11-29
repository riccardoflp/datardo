/**
 * The part of `@babel/generator` the rewriting of a script uses (`src/shared/playground/rewrite.ts`,
 * `playground.rewrite`, D87), bundled with it into the runtime of QuickJS. Version 7 ships no types of its own (they
 * are the package `@types/babel__generator`, which is not a dependency): these are its own, as its documentation gives
 * them, for what Datardo calls.
 */
declare module '@babel/generator' {
  import type { Node } from '@babel/types';

  /** What changes how the code is written. */
  export interface GeneratorOptions {
    /** Writes each node on the line of the source it came from. */
    readonly retainLines?: boolean;
    /** Writes the comments of the nodes. */
    readonly comments?: boolean;
  }

  /** The code written from a tree. */
  export interface GeneratorResult {
    readonly code: string;
  }

  /** Writes the code of a tree. */
  export function generate(ast: Node, options?: GeneratorOptions, code?: string): GeneratorResult;
}
