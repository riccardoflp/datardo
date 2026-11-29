import { describe, expect, it } from 'vitest';
import { commandArguments } from '../../../src/features/console/parse-line';
import { secretArguments } from '../../../src/features/console/secret-arguments';

function argumentsOf(line: string): readonly Uint8Array[] {
  const read = commandArguments(line);
  return read.kind === 'arguments' ? read.arguments : [];
}

describe('console.secret-arguments', () => {
  it('does not mask the key AUTH of the MIGRATE example, after KEYS, and it masks nothing', () => {
    const line = 'MIGRATE 10.0.0.5 6379 "" 0 5000 KEYS orders:1 AUTH';
    expect(secretArguments(argumentsOf(line))).toEqual([]);
    expect(secretArguments(argumentsOf('MIGRATE h 6379 "" 0 5000 AUTH pw KEYS AUTH x'))).toEqual([7]);
  });

  it('marks the values of every parameter that ends as a password, and the rules of a password of ACL SETUSER', () => {
    expect(
      secretArguments(argumentsOf('CONFIG SET tls-key-file-pass a tls-client-key-file-pass b x-secret c')),
    ).toEqual([3, 5, 7]);
    expect(secretArguments(argumentsOf('acl setuser app <old #abc !def on'))).toEqual([3, 4, 5]);
  });

  it('finds no secret at a position the command does not have', () => {
    expect(secretArguments(argumentsOf('HELLO 3 AUTH app'))).toEqual([]);
    expect(secretArguments(argumentsOf('CONFIG SET requirepass'))).toEqual([]);
    expect(secretArguments(argumentsOf("EVAL \"redis.call('AUTH', 's3cret')\" 0"))).toEqual([]);
  });
});
