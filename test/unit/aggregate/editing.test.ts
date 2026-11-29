/**
 * What the editor shows of the cards that change the pipeline of a tab (move, show a stage, the text), and the
 * templates of the stage names.
 */
import { describe, expect, it } from 'vitest';
import { canMove } from '../../../src/features/aggregate/move-stage';
import { valueOf } from '../../../src/features/aggregate/mongosh/parse';
import { lineOf, view } from '../../../src/features/aggregate/show';
import { view as marks } from '../../../src/features/aggregate/stage-marks';
import {
  bodyAfterRename,
  stageTemplate,
  stageTemplateNames,
  stageTemplates,
} from '../../../src/features/aggregate/stage-template';
import { text } from '../../../src/features/aggregate/text';
import { editorOf } from './context';
import { off, stage } from './stages';

const three = [
  stage('$match', '{ status: "paid" }'),
  stage('$group', '{ _id: "$customer" }'),
  stage('$sort', '{ _id: 1 }'),
];

describe('aggregate.stage-template', () => {
  it('suggests the 22 names, $match first and $merge last', () => {
    expect(stageTemplateNames).toHaveLength(22);
    expect(stageTemplateNames[0]).toBe('$match');
    expect(stageTemplateNames.at(-1)).toBe('$merge');
  });

  it('gives a new stage renamed to $lookup the four lines of the template', () => {
    const body = bodyAfterRename({ name: '$match', body: stageTemplate('$match') ?? '' }, '$lookup');
    expect(body).toBe('{\n  from: "collection",\n  localField: "field",\n  foreignField: "_id",\n  as: "joined"\n}');
  });

  it('follows the worked examples', () => {
    const match = stageTemplate('$match') ?? '';
    expect(bodyAfterRename({ name: '$match', body: match }, '$group')).toBe(stageTemplate('$group'));
    expect(bodyAfterRename({ name: '$match', body: '{ status: "paid" }' }, '$group')).toBe('{ status: "paid" }');
    expect(bodyAfterRename({ name: '$match', body: '' }, '$limit')).toBe('10');
    expect(bodyAfterRename({ name: '$match', body: match }, '$densify')).toBe(match);
  });

  it('has templates that all parse', () => {
    for (const [name, body] of stageTemplates) {
      expect(valueOf(body, {}).ok, name).toBe(true);
    }
  });

  it('marks a stage renamed to $out as writing, and not once renamed back', () => {
    expect(marks({ stages: [stage('$out', '"x"')] })[0]?.writes).toBe(true);
    expect(marks({ stages: [stage('$match', '"x"')] })[0]?.writes).toBe(false);
  });
});

describe('aggregate.show', () => {
  it('shows the empty pipeline when there is no stage', () => {
    expect(view({ editor: editorOf([]), readOnly: false }).empty?.text).toBe(text.editor.empty);
  });
});

describe('aggregate.move-stage', () => {
  const list = [stage('$match', '{}'), stage('$sort', '{ a: 1 }'), stage('$limit', '10')];

  it('cannot move the first stage left nor the last right', () => {
    expect(canMove(editorOf(list), 0, 'left')).toBe(false);
    expect(canMove(editorOf(list), 2, 'right')).toBe(false);
    const card = view({ editor: editorOf(list), readOnly: false }).cards;
    expect(card[0]?.moveLeft.disabled).toBe(true);
    expect(card[2]?.moveRight.disabled).toBe(true);
    expect(card[1]?.moveLeft.disabled).toBeUndefined();
  });

  it('marks $search as must be first in place 2, and not in place 1', () => {
    expect(marks(editorOf([stage('$limit', '10'), stage('$search', '{}')]))[1]?.mustBeFirst).toBe(true);
    expect(marks(editorOf([stage('$search', '{}'), stage('$limit', '10')]))[0]?.mustBeFirst).toBe(false);
  });

  it('reads Move up and Move down in the query pane, on the card and in its menu, and moves the same way', () => {
    const shown = view({ editor: editorOf(list), readOnly: false, side: true }).cards[0];
    const moves = [shown?.moveLeft, shown?.moveRight, shown?.menu[0], shown?.menu[1]];
    expect(moves.map((control) => control?.label)).toEqual(['Move up', 'Move down', 'Move up', 'Move down']);
    expect([shown?.moveLeft.icon, shown?.moveRight.icon]).toEqual(['arrow-up', 'arrow-down']);
    const above = view({ editor: editorOf(list), readOnly: false }).cards[0];
    expect([above?.moveLeft.label, above?.moveRight.label]).toEqual(['Move left', 'Move right']);
    // Move down sends what Move right sends.
    expect(shown?.moveRight.args).toEqual(above?.moveRight.args);
  });
});

describe('aggregate.show-stage', () => {
  it('reads the output of stage 1 while it is shown, and the stages enabled for the whole pipeline', () => {
    const shown = editorOf(three, 0);
    expect(lineOf(shown).text).toBe('Output of stage 1 ($match) · ');
    expect(lineOf(shown).showFull?.element).toBe('aggregate.show-stage@toolbar');
    expect(lineOf(editorOf(three)).text).toBe('3 of 3 stages enabled');
  });

  it('names the number of the stage shown and the others', () => {
    const cards = view({ editor: editorOf(three, 0), readOnly: false }).cards;
    expect(cards[0]?.show.label).toBe('Previewing this stage — click to show the full pipeline');
    expect(cards[1]?.show.label).toBe('Show the output up to this stage');
  });
});

describe('aggregate.edit-as-text', () => {
  it('gives the text the hint of a pipeline', () => {
    expect(text.editor.textHint).toBe(
      '[ { $match: { field: "value" } }, { $group: { _id: "$field", n: { $sum: 1 } } } ]',
    );
  });

  it('shows the hint and the line of disabled stages while the text is shown', () => {
    const shown = { stages: [stage('$match', '{}'), off('$limit', '1')], text: { value: '[ { $match: {} } ]' } };
    const drawn = view({ editor: shown, readOnly: false });
    expect(drawn.mode).toBe('text');
    expect(drawn.text?.hint).toBe(text.editor.textHint);
    expect(drawn.line.text.endsWith(' · disabled stages are not shown in text')).toBe(true);
  });
});
