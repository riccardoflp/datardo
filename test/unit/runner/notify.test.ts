import { describe, expect, it } from 'vitest';
import { errorMessage, withoutSecrets } from '../../../src/features/runner/error';
import { notifiesTheSystem } from '../../../src/features/runner/notify';
import { disabledBecause } from '../../../src/features/runner/refuse';

describe('runner.notify', () => {
  it('tells the system when work longer than 30 seconds ends while the window is not in front', () => {
    expect(notifiesTheSystem({ durationMs: 31_000, windowInFront: false, setting: true })).toBe(true);
    expect(notifiesTheSystem({ durationMs: 31_000, windowInFront: true, setting: true })).toBe(false);
    expect(notifiesTheSystem({ durationMs: 29_000, windowInFront: false, setting: true })).toBe(false);
    expect(notifiesTheSystem({ durationMs: 31_000, windowInFront: false, setting: false })).toBe(false);
  });
});

describe('runner.refuse', () => {
  it('says why a control that would certainly be refused is disabled', () => {
    expect(disabledBecause({ connection: 'Production', readOnly: true, connected: true })).toBe(
      'The connection Production is read-only.',
    );
    expect(disabledBecause({ connection: 'Local', readOnly: false, connected: false })).toBe('Local is not connected.');
    expect(disabledBecause({ connection: 'Local', readOnly: false, connected: true, view: 'totals' })).toBe(
      'totals is a view: it cannot be written to.',
    );
    expect(disabledBecause({ connection: 'Local', readOnly: false, connected: true })).toBeUndefined();
  });
});

describe('runner.error', () => {
  it.each([
    [{ code: 13, message: 'not authorized' }, 'not allowed', 'The user of Local is not allowed to do this.'],
    [{ code: 50, message: 'exceeded time limit' }, 'timed out', 'The server took longer than 60 seconds.'],
    [
      { code: 11000, message: 'E11000 duplicate key error collection: shop.users index: email_1 dup key' },
      'conflict',
      'A document with the same email_1 already exists.',
    ],
    [{ name: 'MongoNetworkError', message: 'connection closed' }, 'not connected', 'Local is not connected.'],
    [{ message: 'NOAUTH Authentication required.' }, 'not allowed', 'The user of Local is not allowed to do this.'],
    [{ message: 'WRONGTYPE Operation against a key' }, 'invalid', 'The key holds another type of value.'],
    [
      { message: "READONLY You can't write against a read only replica." },
      'not allowed',
      'This server is a replica and does not accept writes.',
    ],
    [{ message: 'OOM command not allowed' }, 'other', 'The server is out of memory.'],
    [{ message: 'Socket closed unexpectedly' }, 'not connected', 'Local is not connected.'],
    [{ code: 'ENOSPC', message: 'no space left' }, 'disk', 'The disk is full.'],
    [
      { code: 'EACCES', message: 'permission denied', path: 'C:\\out.json' },
      'not allowed',
      'Datardo may not write to C:\\out.json.',
    ],
    [{ code: 'ECONNREFUSED', message: 'connect ECONNREFUSED' }, 'not connected', 'Local is not connected.'],
  ])('gives %o its kind and its message', (error, kind, message) => {
    expect(errorMessage(error, { connection: 'Local' })).toMatchObject({ kind, message });
  });

  it('never shows a password of a connection string', () => {
    const shown = errorMessage(new Error('could not reach mongodb://app:s3cret@host:27017'));
    expect(shown.message).toBe('could not reach mongodb://app:***@host:27017');
    expect(shown.details).not.toContain('s3cret');
    expect(withoutSecrets('redis://:pa55@cache:6379')).toBe('redis://:***@cache:6379');
  });
});
