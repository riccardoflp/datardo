/**
 * What is kept of the pipeline of a collection tab (`aggregate.show`, for `tab.restore`): the text `keptPipeline`
 * writes, which the window writes alike; and the directions of the `$sort` the headers show (`aggregate.sort-column`).
 */
import { describe, expect, it } from 'vitest';
import { sortDirections } from '../../../src/features/aggregate/sort-column';
import { keptPipeline, restoredPipeline, type PipelineEditor } from '../../../src/features/aggregate/types';

const editor: PipelineEditor = {
  stages: [
    { name: '$match', body: '{ status: "paid" }', enabled: true },
    { name: '$limit', body: '10', enabled: false },
    { name: '$sort', body: '{ total: -1, _id: 1 }', enabled: true },
  ],
  shown: 0,
};

describe('aggregate.show keeps the pipeline of a tab', () => {
  it('writes the same text for the same pipeline, however it was built', () => {
    const shuffled = JSON.parse('{"shown":0,"stages":' + JSON.stringify(editor.stages) + '}') as PipelineEditor;
    expect(keptPipeline(shuffled)).toBe(keptPipeline(editor));
    expect(restoredPipeline('not JSON')).toBeUndefined();
    expect(restoredPipeline(undefined)).toBeUndefined();
  });
});

describe('aggregate.sort-column', () => {
  it('gives the headers the directions of the enabled $sort at the point the table shows', () => {
    expect([...sortDirections(editor)]).toEqual([]);
    const whole: PipelineEditor = { stages: editor.stages };
    expect([...sortDirections(whole)]).toEqual([
      ['total', -1],
      ['_id', 1],
    ]);
    const disabled: PipelineEditor = { stages: editor.stages.map((each) => ({ ...each, enabled: false })) };
    expect([...sortDirections(disabled)]).toEqual([]);
  });
});
