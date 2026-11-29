import { describe, expect, it } from 'vitest';
import { inspectorView } from '../../../src/features/compare/page/inspector';
import { int } from './context';

describe('compare.read-details', () => {
  it('shows the whole of a document of 2,000 characters in the inspector island', () => {
    const document = { _id: int(1), text: 'x'.repeat(2000) };
    const preview = `{ _id: 1, text: "${'x'.repeat(222)}…`;
    const shown = inspectorView({ kind: 'only-left', id: int(1), preview }, { kind: 'document', document });
    expect(shown.kind === 'one-side' && shown.document).toContain('x'.repeat(2000));
    expect(shown.kind === 'one-side' && shown.missing).toBe('Missing on the right side');
  });
});
