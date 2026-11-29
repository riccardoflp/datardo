/**
 * Feature: console.command-docs
 *
 * The names, the summaries and the arguments of the server's commands, for autocomplete and for the hint. The core
 * reads them with `COMMAND DOCS` (`core/features/src/console/command_docs.rs`); until its reply arrives, Datardo's
 * built-in list of the commands of Redis 7.2 stands in, without what is newer than the server.
 *
 * The built-in list, `redis-7.2-commands.json`, is made by `test/integration/console/record-replies.test.ts` from
 * `COMMAND DOCS` and `COMMAND INFO` of the test server (Redis 7.4), keeping the commands, subcommands and arguments
 * whose `since` is 7.2 or older, and the flags of `COMMAND INFO`.
 */
import builtinList from './redis-7.2-commands.json';
import type { ArgumentDoc, CommandDoc } from './types';
import { isAtLeast } from './types';

/** The commands a console completes and hints, and where they came from. */
export interface CommandDocs {
  readonly source: 'server' | 'built-in';
  readonly commands: readonly CommandDoc[];
}

/** Datardo's built-in list: the commands of Redis 7.2, with the flags of `COMMAND INFO`. */
export const builtinCommands: readonly CommandDoc[] = (builtinList as { readonly commands: readonly CommandDoc[] })
  .commands;

/** Whether something added in `since` is in a server of `version`. */
function isIn(since: string | undefined, version: string): boolean {
  return since === undefined || since === '' || isAtLeast(version, since);
}

function argumentsFor(found: readonly ArgumentDoc[], version: string): readonly ArgumentDoc[] {
  return found.flatMap((argument) => {
    if (!isIn(argument.since, version)) {
      return [];
    }
    if (argument.arguments === undefined) {
      return [argument];
    }
    const nested = argumentsFor(argument.arguments, version);
    return nested.length === 0 ? [] : [{ ...argument, arguments: nested }];
  });
}

/** The commands, subcommands and arguments a server of `version` has; all of them when the version is unknown. */
export function docsForVersion(commands: readonly CommandDoc[], version: string): readonly CommandDoc[] {
  return commands
    .filter((command) => isIn(command.since, version))
    .map((command) => ({
      ...command,
      arguments: argumentsFor(command.arguments, version),
      subcommands: docsForVersion(command.subcommands, version),
    }));
}

/** The built-in list as a server of `version` has it (rule 4). */
export function builtinDocs(version: string): CommandDocs {
  return { source: 'built-in', commands: docsForVersion(builtinCommands, version) };
}

/** The entry of a command, or of its subcommand when the second word names one. */
export function commandDoc(
  commands: readonly CommandDoc[],
  name: string,
  subcommand: string | undefined,
): CommandDoc | undefined {
  const command = commands.find((each) => each.name === name.toLowerCase());
  if (command === undefined || subcommand === undefined) {
    return command;
  }
  return command.subcommands.find((each) => each.name === `${command.name}|${subcommand.toLowerCase()}`) ?? command;
}
