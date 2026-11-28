/**
 * Formatting beyond one collection (M42): the sections of the Formatting view, and what the toolbar and the column menu
 * show of them.
 */
import { describe, expect, it } from 'vitest';
import { view as columnMenu } from '../../../src/features/table/column-menu';
import { columnByKey, columnsOfDocuments } from '../../../src/features/table/detect-columns';
import { plan as editPlan } from '../../../src/features/table/edit-format-rule';
import {
  rulesByScope,
  rulesInOrder,
  rulesOn,
  withPlaceRules,
  withScopesOff,
} from '../../../src/features/table/format-scopes';
import { view as formattingView, type FormattingState } from '../../../src/features/table/formatting';
import { view as show, type ShowState } from '../../../src/features/table/show';
import { emptyTexts } from '../../../src/features/query/types';
import type { MenuEntry } from '../../../src/features/table/types';
import type { ConnectionView } from '../../../src/shared/connection';
import type { AppStep, Outcome } from '../../../src/shared/feature';
import {
  noFormatting,
  type FormatRule,
  type FormatScope,
  type KeptFormatting,
} from '../../../src/shared/formatting-rules';
import { initialState, type AppState } from '../../../src/shared/state';
import { contextOf, now } from '../query/context';
import { byField, condition, documents } from './formatting';
import { people } from './people';

const where = { connection: 'c-local', database: 'shop', collection: 'orders' };
const local = { id: 'c-local', name: 'Local', engine: 'mongodb' } as unknown as ConnectionView;

/** The rules kept, with these rules in each scope of `shop.orders` on Local. */
function keptWith(
  scopes: Partial<Record<FormatScope, readonly FormatRule[]>>,
  off: readonly FormatScope[] = [],
): KeptFormatting {
  let kept: KeptFormatting = noFormatting;
  kept = withPlaceRules(kept, { scope: 'global' }, scopes.global ?? []);
  kept = withPlaceRules(kept, { scope: 'connection', connection: 'c-local' }, scopes.connection ?? []);
  kept = withPlaceRules(kept, { scope: 'database', connection: 'c-local', database: 'shop' }, scopes.database ?? []);
  kept = withPlaceRules(kept, { scope: 'collection', ...where }, scopes.collection ?? []);
  return off.length === 0 ? kept : withScopesOff(kept, where, off);
}

function stateOf(kept: KeptFormatting): AppState {
  return {
    ...initialState,
    connections: { ...initialState.connections, saved: [local] },
    table: { ...initialState.table, formatting: { hidden: false, ...kept } },
  };
}

function stepsOf(outcome: Outcome): readonly AppStep[] {
  if (outcome.kind !== 'run') {
    throw new Error(`expected a plan, got ${outcome.kind}`);
  }
  return outcome.plan.steps as readonly AppStep[];
}

describe('table.formatting', () => {
  const state = (kept: KeptFormatting, more: Partial<FormattingState> = {}): FormattingState => ({
    sections: rulesByScope(kept, where),
    off: rulesInOrder(kept, where).off,
    names: { database: 'shop', connection: 'Local' },
    problems: new Map(),
    hidden: false,
    documents: documents('{ status: "ok" }'),
    now,
    ...more,
  });

  it('shows four sections with their counts; a section without rules is dimmed', () => {
    const shown = formattingView(
      state(keptWith({ collection: [condition('o', '{}', 'red')], global: [condition('g', '{}', 'gray')] })),
    );
    expect(shown.sections.map((section) => [section.title, section.count, section.dimmed])).toEqual([
      ['This collection', '1', false],
      ['Database shop', 'no rules', true],
      ['Connection Local', 'no rules', true],
      ['Everywhere', '1', false],
    ]);
    expect(shown.empty).toBeUndefined();
    expect(shown.lines.map((line) => line.id)).toEqual(['o', 'g']);
  });

  it("a section's checkbox leaves its rules out of this collection, saved by table.edit-format-rule", () => {
    const kept = keptWith({ global: [condition('g', '{}', 'gray')] });
    const everywhere = formattingView(state(kept)).sections[3];
    expect(everywhere?.check).toMatchObject({ checked: true, change: { kind: 'off', scope: 'global', leftOut: true } });
    const steps = stepsOf(
      editPlan(contextOf('table.edit-format-rule', stateOf(kept)), {
        args: { change: everywhere?.check.change ?? null },
      }),
    );
    expect(steps[0]).toMatchObject({ action: 'table.set-formatting-off', args: { off: ['global'] } });
  });

  it('a rule about a field the table does not have is dimmed, with No <field> in this table.', () => {
    const [line] = formattingView(state(keptWith({ global: [byField('d', 'deleted')] }))).lines;
    expect(line?.absent).toBe('No deleted in this table.');
    expect(line?.tooltip).toContain('No deleted in this table.');
  });

  it("a rule's menu has Move to without its own section, and Copy to with the four", () => {
    const [line] = formattingView(state(keptWith({ collection: [condition('o', '{}', 'red')] }))).lines;
    expect(line?.menu.submenus.map((menu) => [menu.label, menu.entries.map((entry) => entry.label)])).toEqual([
      ['Move to', ['This database', 'This connection', 'Everywhere']],
      ['Copy to', ['This collection', 'This database', 'This connection', 'Everywhere']],
    ]);
  });

  it('the head has By field… and, in its … menu, Export formatting… and Import formatting…', () => {
    const shown = formattingView(state(noFormatting));
    expect(shown.head.add.entries.map((entry) => entry.label)).toEqual(['Condition…', 'By field…']);
    expect(shown.head.more.entries.map((entry) => entry.element)).toEqual([
      'table.export-formatting@inspector',
      'table.import-formatting@inspector',
    ]);
  });
});

describe('table.show', () => {
  const base: ShowState = {
    target: { mode: 'find', view: false, readOnly: false },
    phase: { kind: 'shown' },
    hasRows: true,
    emptyQuery: true,
    columns: [],
    layout: {},
    paging: { page: 1, pageSize: 50, skip: 0, received: 2, count: { kind: 'counted', count: 2, estimated: false } },
    selected: 0,
  };

  it('reads Formatting (4) with one rule on in each scope, and Formatting (3) with Everywhere left out', () => {
    const each = (id: string) => [condition(id, '{}', 'red')];
    const scopes = { collection: each('o'), database: each('d'), connection: each('c'), global: each('g') };
    const label = (kept: KeptFormatting) =>
      show({ ...base, formatting: { on: rulesOn(kept, where), hidden: false, shown: false } }).toolbar.buttons.find(
        (button) => button.element === 'nav.toggle-inspector@toolbar',
      )?.label;
    expect(label(keptWith(scopes))).toBe('Formatting (4)');
    expect(label(keptWith(scopes, ['global']))).toBe('Formatting (3)');
  });
});

describe('table.column-menu', () => {
  const column = columnByKey(columnsOfDocuments(people, []), 'name')!;
  const base = { layout: {}, texts: emptyTexts, target: { mode: 'find', view: true, readOnly: true } as const };
  const labels = (entries: readonly MenuEntry[]) =>
    entries.flatMap((each) => (each.kind === 'entry' ? [each.label] : []));

  it('has Color by this field before Format cells…, in Find and in Aggregate, on a view and read-only; not on #', () => {
    const find = columnMenu({ ...base, column });
    const entry = find.find((each) => each.kind === 'entry' && each.label === 'Color by this field');
    expect(entry).toMatchObject({
      element: 'table.color-by-field@column-menu',
      tip: 'Color the table by the values of name: true and false, a scale for numbers and dates, a color per value',
      args: { field: 'name' },
    });
    expect(labels(find).indexOf('Color by this field')).toBe(labels(find).indexOf('Format cells…') - 1);
    expect(labels(columnMenu({ ...base, column, target: { ...base.target, mode: 'aggregate' } }))).toContain(
      'Color by this field',
    );
    expect(labels(columnMenu({ ...base, column: '#' }))).not.toContain('Color by this field');
  });
});
