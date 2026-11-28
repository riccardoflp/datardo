/**
 * The run of a pipeline: the requests of a page and its count, and their replies as parsed, those recorded from MongoDB
 * 8.2.
 */
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { parse, request, runRequests } from '../../../src/features/aggregate/run';
import { errorMark } from '../../../src/features/aggregate/stage-marks';
import { pipelineSummary } from '../../../src/features/aggregate/to-text';
import type { PipelineEditor } from '../../../src/features/aggregate/types';
import { formattedValue } from '../../../src/features/aggregate/mongosh/format';
import { stepText } from '../../../src/features/runner/step-text';
import type { Json, MongoRequest } from '../../../src/shared/engine-request';
import type { Outcome, ReadRequest } from '../../../src/shared/feature';
import { contextOn, editorAfter, editorOf, local, planOf, withPipeline } from './context';
import { stage } from './stages';

const fixtures = join(import.meta.dirname, '..', '..', 'fixtures', 'replies');

function recorded(name: string): unknown {
  return JSON.parse(readFileSync(join(fixtures, `mongodb-8.2-aggregate-${name}.json`), 'utf8')) as unknown;
}

const paidByCustomer = [
  stage('$match', '{ status: "paid" }'),
  stage('$group', '{ _id: "$customer", total: { $sum: "$total" } }'),
];

function sent(
  editor: PipelineEditor,
  more: Readonly<Record<string, Json>> = {},
  readOnly = false,
): ReadRequest | Outcome {
  return request(contextOn('aggregate.run', readOnly), withPipeline(editor, more)['args'] as Json);
}

function requestsOf(outcome: ReadRequest | Outcome): readonly MongoRequest[] {
  if (outcome.kind !== 'engine') {
    throw new Error(`Expected requests, got ${JSON.stringify(outcome)}`);
  }
  return outcome.requests.map((each) => each.request as MongoRequest);
}

function shell(request: MongoRequest): string {
  const { target } = contextOn('aggregate.run');
  return stepText({ kind: 'engine', connection: local.id, request, writes: false }, target);
}

describe('aggregate.run', () => {
  it('sends the page and the count of the pipeline', () => {
    const [page, count] = requestsOf(sent(editorOf(paidByCustomer)));
    expect(shell(page!)).toBe(
      'db.orders.aggregate([{ $match: { status: "paid" } }, { $group: { _id: "$customer", total: { $sum: "$total" } } }, { $skip: 0 }, { $limit: 50 }], { allowDiskUse: true, maxTimeMS: 60000 })',
    );
    expect(shell(count!)).toBe(
      'db.orders.aggregate([{ $match: { status: "paid" } }, { $group: { _id: "$customer", total: { $sum: "$total" } } }, { $count: "n" }], { allowDiskUse: true, maxTimeMS: 10000 })',
    );
    expect(page?.limit).toBe(50);
    expect(page?.timeLimitMs).toBe(60000);
    expect(count?.timeLimitMs).toBe(10000);
  });

  it('sends the third page of 20 with $skip 40 and $limit 20', () => {
    const [page] = requestsOf(sent(editorOf(paidByCustomer), { page: 3, pageSize: 20 }));
    expect(page?.arguments[0]).toEqual(
      expect.arrayContaining([{ $skip: { $numberInt: '40' } }, { $limit: { $numberInt: '20' } }]),
    );
  });

  it('sends the documents unchanged for a pipeline with no stages', () => {
    const [page] = requestsOf(sent(editorOf([])));
    expect(page?.arguments[0]).toEqual([{ $skip: { $numberInt: '0' } }, { $limit: { $numberInt: '50' } }]);
  });

  it('parses a page and its count recorded from MongoDB 8.2', () => {
    const output = parse([recorded('page'), recorded('count')]);
    expect(output.count).toBe(3);
    expect(output.documents).toHaveLength(3);
    expect(output.documents[0]).toMatchObject({ quantity: { $numberLong: '2' }, total: { $numberDouble: '20.5' } });
  });

  it('parses an empty count as 0 and a failed count as unknown', () => {
    expect(parse([[], recorded('count-empty')])).toEqual({ documents: [], count: 0 });
    expect(parse([[], undefined])).toEqual({ documents: [] });
    const page = parse([recorded('page'), { kind: 'error', message: 'operation exceeded time limit' }]);
    expect(page.count).toBeUndefined();
    expect(page.documents).toHaveLength(3);
  });

  it('gives the message of the server when the page fails, so that the table keeps what it showed', () => {
    const failed = parse([{ kind: 'error', message: 'Unrecognized pipeline stage name: $bogus' }, undefined]);
    expect(failed).toEqual({ documents: [], failure: 'Unrecognized pipeline stage name: $bogus' });
  });

  it('takes the failures of its requests as replies', () => {
    const outcome = sent(editorOf(paidByCustomer));
    expect(outcome).toMatchObject({ kind: 'engine', failedRequests: 'are-replies' });
  });

  it('keeps a NumberLong of the output a NumberLong', () => {
    const [first] = parse([recorded('group'), recorded('count')]).documents;
    const quantity = (first as Record<string, Json>)['quantity'] as Json;
    expect(formattedValue(quantity, { kind: 'one-line' })).toBe('NumberLong(9)');
  });

  it('runs the whole pipeline first when Run is pressed while a stage is shown', () => {
    const outcome = sent(editorOf(paidByCustomer, 0), { whole: true });
    const plan = planOf(outcome);
    expect(editorAfter(plan).shown).toBeUndefined();
    expect(plan.after[0]).toMatchObject({ kind: 'start', feature: 'aggregate.run' });
  });

  it('keeps the stage shown for Ctrl+Enter in a body', () => {
    const [page] = requestsOf(sent(editorOf(paidByCustomer, 0)));
    expect(page?.arguments[0]).toHaveLength(3);
  });

  it('sends nothing for a stage that does not parse, and marks it', () => {
    const broken = editorOf([stage('$match', '{}'), stage('$group', '{ _id: ')]);
    expect(sent(broken)).toEqual({
      kind: 'refuse',
      code: 'aggregate.run/invalid-stage',
      message: 'Stage 2 ($group): JSON5: invalid end of input at 1:8',
    });
    expect(errorMark(broken, {})).toEqual({
      stage: 1,
      message: 'Stage 2 ($group): JSON5: invalid end of input at 1:8',
    });
  });

  it('runs on a read-only connection', () => {
    expect(requestsOf(sent(editorOf(paidByCustomer), {}, true))).toHaveLength(2);
  });

  it('starts aggregate.write-output for a pipeline that ends with $out', () => {
    const plan = planOf(sent(editorOf([stage('$match', '{}'), stage('$out', '"x"')])));
    expect(plan.steps).toEqual([]);
    expect(plan.after[0]).toMatchObject({ kind: 'start', feature: 'aggregate.write-output' });
  });

  it('names a pipeline by its stages', () => {
    expect(pipelineSummary(paidByCustomer)).toBe('$match → $group');
  });

  it('builds the requests of a page from a pipeline', () => {
    const place = {
      connection: 'c' as never,
      connectionName: 'L',
      readOnly: false,
      database: 'shop',
      collection: 'orders',
      view: false,
    };
    expect(runRequests(place, [], 2, 10)[0]?.arguments[0]).toEqual([
      { $skip: { $numberInt: '10' } },
      { $limit: { $numberInt: '10' } },
    ]);
  });
});
