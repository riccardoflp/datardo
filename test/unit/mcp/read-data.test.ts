import { describe, expect, it } from 'vitest';
import {
  commandShape,
  errorText,
  hiddenWithoutReadData,
  mcpSettings,
  offeredTools,
  pipelineShape,
  shapeOf,
  titleWithoutValues,
  validatorShape,
} from '../../../src/features/mcp/read-data';
import type { ToolDefinition } from '../../../src/features/mcp/types';
import { failed, mcpState } from './harness';

const off = mcpState({ settings: { 'datardo.mcp.readData': false } }).settings;
const on = mcpState().settings;

const conversion = {
  ...failed("Failed to parse number 'ada@example.com' in $convert", 241),
  codeName: 'ConversionFailure',
};

const masked = 'server error 241 (ConversionFailure); its text is left out because datardo.mcp.readData is off';

/** A tool as the server declares it, with no argument. */
function tool(name: string, readsData: boolean): ToolDefinition {
  return {
    name,
    title: name,
    description: name,
    inputSchema: { type: 'object', properties: {}, additionalProperties: false },
    readsData,
    group: 'mcp.data-tools',
  };
}

describe('mcp.read-data', () => {
  it('names the eight tools left out of tools/list with the setting off', () => {
    expect([...hiddenWithoutReadData].sort()).toEqual(
      [
        'find_documents',
        'aggregate',
        'distinct_values',
        'explain_query',
        'watch_changes',
        'write_history',
        'datardo_write_details',
        'redis_read_value',
      ].sort(),
    );
  });

  it('keeps the other tools offered with the setting off, and offers every tool again once it is on', () => {
    const tools = [tool('find_documents', true), tool('describe_collection', false), tool('redis_read_value', true)];
    expect(offeredTools(tools, mcpSettings(off)).map((each) => each.name)).toEqual(['describe_collection']);
    expect(offeredTools(tools, mcpSettings(on))).toEqual(tools);
  });

  it("replaces a server's error by its code, and keeps the text of errors that are not the server's", () => {
    expect(errorText(conversion, { readData: false })).toBe(masked);
    expect(errorText(conversion, { readData: true })).toBe(conversion.message);
    expect(errorText(failed('connection 1 to 127.0.0.1:27017 closed'), { readData: false })).toBe(
      'connection 1 to 127.0.0.1:27017 closed',
    );
    expect(errorText(failed('MongoDB did not answer in time.'), { readData: false })).toBe(
      'MongoDB did not answer in time.',
    );
    expect(errorText({ kind: 'error', message: 'ERR wrong type' }, { readData: false })).toBe('ERR wrong type');
  });

  it('gives the worked examples', () => {
    expect(
      validatorShape({
        $jsonSchema: { required: ['plan'], properties: { plan: { bsonType: 'string', enum: ['free', 'pro'] } } },
      }),
    ).toBe('{ $jsonSchema: { required: ["plan"], properties: { plan: { bsonType: "string", enum: ? } } } }');
    expect(validatorShape({ status: { $in: ['a', 'b'] }, total: { $gte: 0 } })).toBe(
      '{ status: { $in: ? }, total: { $gte: ? } }',
    );
    expect(pipelineShape([{ $match: { status: 'paid' } }])).toBe('[ { $match: { status: ? } } ]');
    expect(shapeOf({ _id: 7 })).toBe('{ _id: ? }');
  });

  it('writes the shapes of queries and commands with ? for every value', () => {
    expect(shapeOf({ status: 'paid', total: { $gt: 100 } })).toBe('{ status: ?, total: { $gt: ? } }');
    expect(shapeOf({ $or: [{ a: 1 }, { b: { $in: [1, 2] } }] })).toBe('{ $or: [ { a: ? }, { b: { $in: ? } } ] }');
    expect(shapeOf({ $set: { email: 'ada@example.com' } })).toBe('{ $set: { email: ? } }');
    expect(commandShape(['HSET', 'user:1', 'name', 'Ada'])).toBe('HSET ? ? ?');
  });

  it('takes the values out of a title of the undo history', () => {
    expect(titleWithoutValues('Delete document ObjectId("65f1…a2c")')).toBe('Delete document');
  });
});
