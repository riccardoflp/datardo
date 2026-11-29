import { describe, expect, it } from 'vitest';
import { diagramChoices, diagramOf, firstDiagram, keptDiagram } from '../../../src/features/relation/model/page';
import { tabId } from '../../../src/shared/ids';
import { initialRelationState, reduceRelation } from '../../../src/shared/state/relation';

describe('relation.diagram', () => {
  it('keeps Sample, Keys only, the moved boxes and the scale with the tab, read back made valid', () => {
    const kept = { sample: 2000, keysOnly: true, moved: [{ name: 'orders', left: 200, top: 40 }], scale: 0.5 } as const;
    const choices = diagramChoices(kept);
    expect(Object.keys(choices)).toEqual(['diagram']);
    expect(keptDiagram(choices)).toEqual(kept);
    expect(keptDiagram(undefined)).toEqual(firstDiagram);
    expect(keptDiagram({ diagram: '{' })).toEqual(firstDiagram);
    expect(diagramOf({ sample: 7, scale: -1, moved: [{ name: 'x' }, 'y'] })).toEqual(firstDiagram);
  });

  it('keeps what the diagram tab reads, and the box asked to be selected, until the tab closes', () => {
    const tab = tabId('t1');
    let state = reduceRelation(initialRelationState, { slice: 'relation', type: 'select', tab, collection: 'orders' });
    state = reduceRelation(state, {
      slice: 'relation',
      type: 'diagram-read',
      tab,
      progress: 'Sampling 3 collections…',
    });
    expect(state.diagrams[tab]).toEqual({
      progress: 'Sampling 3 collections…',
      select: { number: 1, collection: 'orders' },
    });
    state = reduceRelation(state, { slice: 'relation', type: 'diagram-read', tab, error: 'not authorized' });
    expect(state.diagrams[tab]).toEqual({ error: 'not authorized', select: { number: 1, collection: 'orders' } });
    state = reduceRelation(state, { slice: 'relation', type: 'diagram-closed', tab });
    expect(state.diagrams[tab]).toBeUndefined();
  });
});
