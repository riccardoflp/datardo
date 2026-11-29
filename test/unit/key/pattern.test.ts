import { describe, expect, it } from 'vitest';
import { pattern } from '../../../src/features/key/pattern';

describe('key.pattern', () => {
  it.each([
    ['', '*', false],
    ['orders', '*orders*', true],
    ['orders:', '*orders:*', true],
    ['orders:*', 'orders:*', false],
    ['user:?', 'user:?', false],
    ['user:[0-9]*', 'user:[0-9]*', false],
    ['50%', '*50%*', true],
    ['what\\?', 'what\\?', false],
    ['a b', '*a b*', true],
    ['Orders', '*Orders*', true],
  ])('gives the typed text %j the pattern %j', (typed, expected, plain) => {
    expect(pattern({ kind: 'typed', text: typed })).toEqual({ pattern: expected, plain });
  });

  it('gives the namespaces orders: and a[1]: the patterns orders:* and a\\[1\\]:*', () => {
    expect(pattern({ kind: 'namespace', namespace: 'orders:' })).toEqual({ pattern: 'orders:*', plain: false });
    expect(pattern({ kind: 'namespace', namespace: 'a[1]:' })).toEqual({ pattern: 'a\\[1\\]:*', plain: false });
  });

  it('keeps a leading space in the pattern', () => {
    expect(pattern({ kind: 'typed', text: ' orders' })).toEqual({ pattern: '* orders*', plain: true });
  });
});
