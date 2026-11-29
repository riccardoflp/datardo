import { describe, expect, it } from 'vitest';
import { fieldOrderPath, type FieldRow } from '../../../src/features/compare/field-diff';
import { inspectorView } from '../../../src/features/compare/page/inspector';
import { double, int } from './context';

/** How the inspector island shows a document that differs in `rows`. */
function shownRows(rows: readonly FieldRow[]): unknown {
  const shown = inspectorView({ kind: 'different', id: int(1), rows, summary: '' }, undefined);
  return shown.kind === 'different' && shown.rows;
}

describe('compare.field-diff', () => {
  it('shows a field only on the left with — on the right and the tooltip The field is missing', () => {
    expect(shownRows([{ path: 'a', left: int(1) }])).toEqual([
      { kind: 'field', path: 'a', left: { text: '1' }, right: { text: '—', hint: 'The field is missing' } },
    ]);
  });

  it('shows the row (field order) as one sentence across the two value columns', () => {
    expect(shownRows([{ path: fieldOrderPath }])).toEqual([
      { kind: 'field-order', path: '(field order)', text: 'Same fields and values in a different order' },
    ]);
  });

  it('shows the BSON types beside values that look the same', () => {
    const rows: readonly FieldRow[] = [{ path: 'n', left: int(1), right: double('1.0'), types: ['int', 'double'] }];
    expect(shownRows(rows)).toEqual([
      { kind: 'field', path: 'n', left: { text: '1', type: 'int' }, right: { text: '1', type: 'double' } },
    ]);
  });
});
