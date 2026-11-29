import { describe, expect, it } from 'vitest';
import { isOffered } from '../../../src/features/nav/toggle-inspector';
import { commands } from '../../../src/features/nav/commands';
import { input, local, ordersTab } from './inputs';

describe('nav.toggle-inspector', () => {
  it('is Ctrl+Shift+B, and is not offered on Home', () => {
    expect(commands.find((each) => each.id === 'nav.toggle-inspector')?.key).toBe('Ctrl+Shift+B');
    expect(isOffered(input())).toBe(false);
  });

  it('is offered on a collection tab as the main process knows it, without the inspection of the window', () => {
    const { inspection: _inspection, ...known } = ordersTab;
    expect(isOffered(input({ connections: [local], activeTab: known }))).toBe(true);
  });

  it('with the island hidden, Show inspector is offered on a keys tab', () => {
    const keys = {
      kind: 'keys',
      connection: local.id,
      database: 0,
      separator: ':',
      inspection: { selected: 0, emptyLine: '' },
    } as const;
    expect(isOffered(input({ activeTab: keys, nav: { inspectorHidden: true } }))).toBe(true);
  });
});
