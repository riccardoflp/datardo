/**
 * How the script of a playground is parsed, once, for its statements and for its rewriting (`playground.statements`,
 * `playground.rewrite`): with `@babel/parser` (D87), as a script of the latest ECMAScript, with `await` and `return`
 * allowed at the top level and a `#!` line allowed at the start. Parsing runs nothing (R9.1).
 */
import { parse } from '@babel/parser';
import type { Program } from '@babel/types';

/** A syntax error of a script, with the parser's message and its line and column, both from 1. */
export interface ScriptSyntaxError {
  readonly kind: 'syntax-error';
  /** The parser's message without its position: `Unexpected token`. */
  readonly message: string;
  readonly line: number;
  readonly column: number;
}

/** A script parsed, or why it could not be. */
export type ParsedScript = { readonly kind: 'parsed'; readonly program: Program } | ScriptSyntaxError;

/** Where the parser says its error is: its line from 1 and its column from 0. */
interface ErrorPosition {
  readonly loc?: { readonly line: number; readonly column: number };
}

/** Parses the text of a script. */
export function parsedScript(source: string): ParsedScript {
  try {
    // A `#!` line is the program's `interpreter`, which Babel reads by default and the rewriting leaves out.
    const program = parse(source, {
      sourceType: 'script',
      allowAwaitOutsideFunction: true,
      allowReturnOutsideFunction: true,
    }).program;
    return { kind: 'parsed', program };
  } catch (error) {
    // Babel throws a SyntaxError with `loc` for every text it cannot read; anything else is a fault of Datardo.
    if (!(error instanceof SyntaxError)) {
      throw error;
    }
    const loc = (error as SyntaxError & ErrorPosition).loc;
    return {
      kind: 'syntax-error',
      message: error.message.replace(/\s*\(\d+:\d+\)$/u, ''),
      line: loc?.line ?? 1,
      column: (loc?.column ?? 0) + 1,
    };
  }
}
