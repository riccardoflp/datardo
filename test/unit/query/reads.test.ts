import { describe, expect, it } from 'vitest';
import type { Json } from '../../../src/shared/engine-request';
import * as count from '../../../src/features/query/count';
import * as hints from '../../../src/features/query/field-hints';
import * as run from '../../../src/features/query/run';
import { emptyTexts, type QueryTexts } from '../../../src/features/query/types';
import { now } from './context';

describe('query.run', () => {
  it('refuses a filter that is not mongosh syntax, and a sort that is not an object, outlining the field', () => {
    const filter = run.checkedQuery({ ...emptyTexts, filter: '{ status: }' }, now);
    expect(filter).toMatchObject({
      ok: false,
      code: 'query.run/syntax',
      message: 'Invalid query syntax — check the highlighted field.',
      invalid: ['filter'],
    });
    const sort = run.checkedQuery({ ...emptyTexts, sort: '[1]' }, now);
    expect(!sort.ok && [sort.code, sort.invalid]).toEqual(['query.run/syntax', ['sort']]);
  });

  it('refuses a Skip and a Limit that are not whole numbers', () => {
    const checked = (texts: Partial<QueryTexts>) => run.checkedQuery({ ...emptyTexts, ...texts }, now);
    expect(checked({ skip: '-1' })).toMatchObject({
      code: 'query.run/skip',
      message: 'Skip must be a whole number, 0 or more.',
    });
    expect(checked({ skip: '2.5' })).toMatchObject({ code: 'query.run/skip' });
    expect(checked({ limit: '0' })).toMatchObject({
      code: 'query.run/limit',
      message: 'Limit must be a whole number, 1 or more, or empty.',
    });
    expect(checked({ limit: 'x' })).toMatchObject({ code: 'query.run/limit' });
  });

  it('reads ISODate() as the time the query was run, and keeps the type of a value on the way to the server', () => {
    const checked = run.checkedQuery(
      { ...emptyTexts, filter: '{ at: { $lt: ISODate() }, qty: NumberLong("9007199254740993") }' },
      now,
    );
    expect(checked.ok && checked.query.filter).toEqual({
      at: { $lt: { $date: { $numberLong: String(now) } } },
      qty: { $numberLong: '9007199254740993' },
    });
  });

  it('shows an error of the server in its own words', () => {
    expect(run.failureLine({ code: 2, message: 'unknown operator: $foo' }, 60_000)).toEqual({
      message: 'unknown operator: $foo',
      details: 'unknown operator: $foo',
      runAgain: true,
    });
    expect(run.cancelledLine).toEqual({ message: 'Query cancelled.', runAgain: true });
  });
});

describe('runner.cancel', () => {
  it('says Query cancelled. with Run again for a cancelled query, also when the server refused $currentOp', () => {
    // The runner ends a cancelled read as cancelled whether or not the server let it kill the operation
    // (core/runner/src/kill.rs › runner_cancel): the error line is the same.
    expect(run.cancelledLine).toEqual({ message: 'Query cancelled.', runAgain: true });
  });
});

describe('query.count', () => {
  it('writes a count of 1,204 as 1,204', () => {
    expect(count.countWritten(1204)).toBe('1,204');
    expect(count.countWritten(1_000_000)).toBe('1,000,000');
    expect(count.countWritten(12)).toBe('12');
  });
});

describe('query.field-hints', () => {
  it('gives the share of a field and its 10 most frequent values, the most frequent first', () => {
    const documents: Json[] = Array.from({ length: 500 }, (_, index) =>
      index < 400 ? { status: `s${String(index % 12)}`, n: index < 300 ? 'common' : 'other' } : {},
    );
    const status = hints.hintsOfDocuments(documents).find((hint) => hint.path === 'status');
    expect(status?.ratio).toBe(0.8);
    expect(status?.values).toHaveLength(10);
    const n = hints.hintsOfDocuments(documents).find((hint) => hint.path === 'n');
    expect(n?.values).toEqual([
      { value: 'common', count: 300 },
      { value: 'other', count: 100 },
    ]);
  });
});
