import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { initialState } from '../../../src/shared/state';

describe("the Rust core's initial state", () => {
  it('is the initial state of the window', () => {
    // The stub core of core/app answers `state` with this file until the state is ported (D76).
    const path = join(import.meta.dirname, '../../../core/app/src/initial-state.json');
    const rust: unknown = JSON.parse(readFileSync(path, 'utf8'));
    expect(rust).toStrictEqual(JSON.parse(JSON.stringify(initialState)));
  });
});
