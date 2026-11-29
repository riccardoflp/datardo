/**
 * What the cards of the console area share: a reply with every RESP type kept apart, the session of the console's own
 * connection, the arguments and the documentation of a command, versions compared, and the console's state as the
 * views read it.
 */
import type { CommandArguments } from '../../shared/state/consoles';
import type { TypedReply } from '../../shared/typed-reply';

export type {
  CommandArguments,
  ConsoleSession,
  ConsoleState,
  OutputEntry,
  Protocol,
} from '../../shared/state/consoles';

/** A reply of the server with every RESP type kept apart (`console.reply`). */
export type Reply = TypedReply;

/** The types of an argument in `COMMAND DOCS`. */
export type ArgumentType =
  'string' | 'integer' | 'double' | 'key' | 'pattern' | 'unix-time' | 'pure-token' | 'oneof' | 'block';

/** One argument of a command, as `COMMAND DOCS` describes it. */
export interface ArgumentDoc {
  readonly name: string;
  readonly type: ArgumentType;
  readonly displayText?: string;
  readonly token?: string;
  /** `optional`, `multiple`, `multiple_token`. */
  readonly flags: readonly string[];
  readonly since?: string;
  /** For `oneof` and `block`. */
  readonly arguments?: readonly ArgumentDoc[];
}

/** One command, or one subcommand named `<command>|<subcommand>`, as `COMMAND DOCS` describes it. */
export interface CommandDoc {
  /** In lower case, as the server names it: `set`, `config|set`. */
  readonly name: string;
  readonly summary: string;
  readonly since: string;
  readonly group: string;
  readonly arguments: readonly ArgumentDoc[];
  readonly subcommands: readonly CommandDoc[];
  readonly deprecated?: { readonly since: string; readonly replacedBy: string };
  /** The flags of `COMMAND INFO`, in the built-in list only. */
  readonly flags?: readonly string[];
}

const decoder = new TextDecoder();

/** An argument as text, for comparing names and option words; bytes that are not text become U+FFFD. */
export function argumentText(argument: Uint8Array | undefined): string {
  return argument === undefined ? '' : decoder.decode(argument);
}

/** The words of a command in upper case, for the rules that compare names and option words without case. */
export function upperWords(command: CommandArguments): readonly string[] {
  return command.map((argument) => argumentText(argument).toUpperCase());
}

/** The version numbers of a version: `7.2.4` gives `[7, 2, 4]`. */
export function versionNumbers(version: string): readonly number[] {
  return version.split('.').map((part) => Number.parseInt(part, 10) || 0);
}

/** Whether `version` is at least `least`, number by number; an unknown (empty) version is taken as the newest. */
export function isAtLeast(version: string, least: string): boolean {
  if (version === '') {
    return true;
  }
  const have = versionNumbers(version);
  const want = versionNumbers(least);
  for (let index = 0; index < want.length; index += 1) {
    const difference = (have[index] ?? 0) - (want[index] ?? 0);
    if (difference !== 0) {
      return difference > 0;
    }
  }
  return true;
}
