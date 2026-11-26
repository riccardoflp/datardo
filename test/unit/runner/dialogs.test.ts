import { describe, expect, it } from 'vitest';
import { dialogBehavior, dialogWidthPx, isDialogOpen, view as dialogView } from '../../../src/features/nav/dialog';
import { answersOf, initialValues, view as askView } from '../../../src/features/runner/ask';
import { view as confirmView } from '../../../src/features/runner/confirm';
import { featureId, type QuestionId } from '../../../src/shared/ids';
import type { Question } from '../../../src/shared/question';
import type { Confirmation, OpenDialog } from '../../../src/shared/state/runner';

const nameQuestion: Question = {
  title: 'Rename collection',
  button: 'Rename',
  fields: [
    {
      kind: 'text',
      key: 'name',
      label: 'New name',
      default: 'orders',
      rules: [{ kind: 'not-empty', message: "The name can't be empty." }],
    },
  ],
};

const pickQuestion: Question = {
  title: 'Choose a database',
  button: 'Choose',
  fields: [
    {
      kind: 'pick-one',
      key: 'database',
      label: 'Database',
      choices: Array.from({ length: 12 }, (_, index) => ({ value: `db${String(index)}`, label: `db${String(index)}` })),
    },
  ],
};

function confirmation(danger: Confirmation['danger'], steps = 3): Confirmation {
  return {
    title: 'Delete keys',
    danger,
    steps: Array.from({ length: steps }, (_, index) => ({ text: `DEL key:${String(index + 1)}` })),
    undoLine: 'It can be undone from the Undo history.',
    touches: `${String(steps)} keys`,
  };
}

const destructive = { kind: 'destructive' as const, text: 'Delete the keys?', button: 'Delete', name: 'orders' };

function dialog(open: Readonly<Record<string, unknown>>): OpenDialog {
  return { ...open, id: 'q1' as QuestionId, feature: featureId('test.feature') } as OpenDialog;
}

describe('nav.dialog', () => {
  it('shows one dialog at a time; the others wait', () => {
    const first = dialog({ kind: 'question', question: nameQuestion });
    const second = dialog({ kind: 'question', question: pickQuestion });
    expect(dialogView({ dialogs: [first, second] })).toMatchObject({ shown: first, waiting: 1 });
    expect(dialogView({ dialogs: [] })).toEqual({ waiting: 0 });
    expect(isDialogOpen({ dialogs: [first] })).toBe(true);
    expect(isDialogOpen({ dialogs: [] })).toBe(false);
  });

  it('puts the focus on the first field of a form, on Cancel of a confirmation, on the name of a destructive one', () => {
    const form = dialogView({ dialogs: [dialog({ kind: 'question', question: nameQuestion })] });
    expect(form.behavior).toMatchObject({ kind: 'form', focus: 'first-field' });
    const confirm = dialogView({
      dialogs: [
        dialog({
          kind: 'confirmation',
          confirmation: confirmation({ kind: 'confirm', text: 'Delete?', button: 'Delete' }),
        }),
      ],
    });
    expect(confirm.behavior).toMatchObject({ kind: 'confirm', focus: 'cancel' });
    const named = dialogView({ dialogs: [dialog({ kind: 'confirmation', confirmation: confirmation(destructive) })] });
    expect(named.behavior).toMatchObject({ kind: 'destructive', focus: 'name-field', enterInFieldConfirms: false });
  });

  it('closes on a click outside only for a list to pick from', () => {
    expect(dialogView({ dialogs: [dialog({ kind: 'question', question: pickQuestion })] }).behavior).toMatchObject({
      kind: 'pick',
      closesOnClickOutside: true,
    });
    expect(dialogBehavior('form').closesOnClickOutside).toBe(false);
    expect(dialogBehavior('confirm').closesOnClickOutside).toBe(false);
  });

  it('is 560 pixels wide at most', () => {
    expect(dialogWidthPx).toBe(560);
  });
});

describe('runner.ask', () => {
  it('names its button by the question and shows its title', () => {
    const shown = askView({
      question: nameQuestion,
      values: initialValues(nameQuestion),
      filters: {},
      touched: new Set(),
    });
    expect(shown).toMatchObject({ title: 'Rename collection', button: 'Rename', buttonEnabled: true });
  });

  it('shows a default filled in', () => {
    expect(initialValues(nameQuestion)).toEqual({ name: 'orders' });
    expect(answersOf(nameQuestion, initialValues(nameQuestion))).toEqual({ name: 'orders' });
  });

  it('shows the message of a text that is not valid under its field, and disables the button', () => {
    const shown = askView({ question: nameQuestion, values: { name: '' }, filters: {}, touched: new Set(['name']) });
    expect(shown.fields[0]?.problem).toBe("The name can't be empty.");
    expect(shown.buttonEnabled).toBe(false);
  });

  it('has a filter field for a list of more than 8 choices', () => {
    const shown = askView({ question: pickQuestion, values: {}, filters: { database: 'db1' }, touched: new Set() });
    expect(shown.fields[0]?.filtered).toBe(true);
    expect(shown.fields[0]?.choices.map((choice) => choice.value)).toEqual(['db1', 'db10', 'db11']);
    expect(shown.buttonEnabled).toBe(false);
  });
});

describe('runner.confirm', () => {
  it('shows the first 20 steps, and the others behind "and N more"', () => {
    const many = confirmation({ kind: 'confirm', text: 'Delete?', button: 'Delete' }, 57);
    const shown = confirmView({ confirmation: many, typed: '', showAll: false });
    expect(shown.steps).toHaveLength(20);
    expect(shown.more).toBe('and 37 more');
    expect(confirmView({ confirmation: many, typed: '', showAll: true }).steps).toHaveLength(57);
  });

  it('enables the button of a destructive plan only when the name is typed exactly', () => {
    const shown = (typed: string): ReturnType<typeof confirmView> =>
      confirmView({ confirmation: confirmation(destructive), typed, showAll: false });
    expect(shown('').nameField).toEqual({ label: 'Type orders to confirm', name: 'orders' });
    expect(shown('').buttonLook).toBe('danger');
    expect(shown('Orders').buttonEnabled).toBe(false);
    expect(shown('orders ').buttonEnabled).toBe(false);
    expect(shown('orders').buttonEnabled).toBe(true);
  });
});
