import { describe, expect, it } from 'vitest';
import { syntaxLine } from '../../../src/features/console/argument-hint';
import { builtinCommands, builtinDocs, commandDoc } from '../../../src/features/console/command-docs';

function names(commands: readonly { readonly name: string }[]): readonly string[] {
  return commands.map((command) => command.name);
}

describe('console.command-docs', () => {
  it('on Redis 6.2 leaves out of the built-in list what came in 7.0', () => {
    const result = builtinDocs('6.2.14');
    expect(result.source).toBe('built-in');
    for (const name of ['fcall', 'function', 'eval_ro', 'lmpop', 'sintercard']) {
      expect(names(result.commands)).not.toContain(name);
    }
    expect(names(result.commands)).toContain('getdel');
  });

  it('on Redis 6.2 hints SET with GET and EXAT, and EXPIRE without NX', () => {
    const commands = builtinDocs('6.2.14').commands;
    const set = commandDoc(commands, 'set', undefined);
    const expire = commandDoc(commands, 'expire', undefined);
    expect(set === undefined ? '' : syntaxLine(set).syntax).toContain('[GET]');
    expect(set === undefined ? '' : syntaxLine(set).syntax).toContain('EXAT unix-time-seconds');
    expect(expire === undefined ? '' : syntaxLine(expire).syntax).toBe('EXPIRE key seconds');
  });

  it('completes from the built-in list while the reply has not arrived', () => {
    expect(names(builtinCommands)).toContain('getrange');
    expect(names(builtinCommands)).not.toContain('hexpire');
    expect(commandDoc(builtinCommands, 'config', 'set')?.name).toBe('config|set');
  });
});
