import { describe, expect, it } from 'vitest';
import { readsOf } from '../../../src/features/server/show';
import { isReadByAutoRefresh, unavailableSentence } from '../../../src/features/server/unavailable';
import { cacheLocal, refusedPart } from './context';

describe('server.unavailable', () => {
  const examples: readonly (readonly [string, string, string])[] = [
    [
      'CLIENT LIST',
      "NOPERM this user has no permissions to run the 'client' command or its subcommand",
      "CLIENT LIST needs a user that may run it: NOPERM this user has no permissions to run the 'client' command or its subcommand",
    ],
    [
      'CLIENT LIST',
      "NOPERM User app has no permissions to run the 'client|list' command",
      "CLIENT LIST needs a user that may run it: NOPERM User app has no permissions to run the 'client|list' command",
    ],
    [
      'CONFIG GET',
      "ERR unknown command 'CONFIG', with args beginning with: 'GET' '*'",
      "This server does not allow CONFIG GET: ERR unknown command 'CONFIG', with args beginning with: 'GET' '*'",
    ],
    [
      'MEMORY DOCTOR',
      "ERR Unknown subcommand or wrong number of arguments for 'DOCTOR'. Try MEMORY HELP.",
      "This server does not allow MEMORY DOCTOR: ERR Unknown subcommand or wrong number of arguments for 'DOCTOR'. Try MEMORY HELP.",
    ],
    [
      'INFO',
      'LOADING Redis is loading the dataset in memory',
      'The server is loading its data and does not answer INFO yet: LOADING Redis is loading the dataset in memory',
    ],
    ['SLOWLOG GET', 'ERR something else', 'ERR something else'],
  ];

  it.each(examples)('%s answered %s gives its sentence', (command, reply, sentence) => {
    expect(unavailableSentence(command, reply).sentence).toBe(sentence);
  });

  it('NOPERM is not allowed and not there are not tried again by themselves; LOADING and others are', () => {
    expect(unavailableSentence('CLIENT LIST', 'NOPERM no')).toMatchObject({ kind: 'not-allowed', retries: false });
    expect(unavailableSentence('CONFIG GET', 'ERR unknown command')).toMatchObject({
      kind: 'not-there',
      retries: false,
    });
    expect(unavailableSentence('INFO', 'LOADING wait')).toMatchObject({ kind: 'loading', retries: true });
    expect(unavailableSentence('SLOWLOG GET', 'ERR other')).toMatchObject({ kind: 'other', retries: true });
  });

  it('after a NOPERM for CLIENT LIST, the automatic refresh does not send it; Refresh and choosing the section do', () => {
    const last = { clients: refusedPart('CLIENT LIST', 'NOPERM no') };
    const input = { connection: cacheLocal.id, last };
    expect(isReadByAutoRefresh(last.clients)).toBe(false);
    expect(readsOf('clients', 'auto', input)).toEqual([]);
    expect(readsOf('clients', 'refresh', input).map((each) => each.read)).toEqual(['server.read-clients']);
    expect(readsOf('clients', 'chosen', input).map((each) => each.read)).toEqual(['server.read-clients']);
  });

  it('after a LOADING for INFO, the automatic refresh sends INFO again', () => {
    const last = { info: refusedPart('INFO', 'LOADING Redis is loading the dataset in memory') };
    expect(readsOf('overview', 'auto', { connection: cacheLocal.id, last }).map((each) => each.read)).toEqual([
      'server.read-info',
    ]);
  });
});
