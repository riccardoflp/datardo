import { describe, expect, it } from 'vitest';
import { isInspectorWanted, loadingSignDelayMs, view } from '../../../src/features/nav/inspector';
import { isOffered } from '../../../src/features/nav/toggle-inspector';
import { input, local, ordersTab } from './inputs';

const connections = [local];

describe('nav.inspector', () => {
  it('on a collection tab with no row selected is not shown, and the page takes its room', () => {
    const none = { ...ordersTab, inspection: { selected: 0, emptyLine: 'Select a document to see it here.' } };
    expect(view(input({ connections, activeTab: none }))).toEqual({ kind: 'not-shown', why: 'nothing-selected' });
    expect(view(input({ connections, activeTab: ordersTab }))).toEqual({ kind: 'not-shown', why: 'nothing-selected' });
    expect(isInspectorWanted(input({ connections, activeTab: none }))).toBe(false);
  });

  it('selecting a row shows it with Hide inspector; the Formatting view shows it with nothing selected', () => {
    const one = { ...ordersTab, inspection: { selected: 1, title: 'orders · 65f1…a2c', emptyLine: '' } };
    expect(view(input({ connections, activeTab: one }))).toMatchObject({
      kind: 'shown',
      hide: { label: 'Hide inspector' },
    });
    expect(isInspectorWanted(input({ connections, activeTab: one }))).toBe(true);
    const formatting = input({ connections, activeTab: ordersTab, nav: { inspectorView: 'formatting' } });
    expect(view(formatting)).toMatchObject({ kind: 'shown', body: { kind: 'formatting' } });
    expect(isInspectorWanted(formatting)).toBe(true);
  });

  it('shows what the active tab has selected', () => {
    const one = { ...ordersTab, inspection: { selected: 1, title: 'orders · 65f1…a2c', emptyLine: '' } };
    expect(view(input({ connections, activeTab: one }))).toMatchObject({
      title: 'orders · 65f1…a2c',
      body: { kind: 'selected' },
    });
  });

  it('selecting three rows reads 3 selected', () => {
    const three = { ...ordersTab, inspection: { selected: 3, emptyLine: 'Select a document to see it here.' } };
    expect(view(input({ connections, activeTab: three }))).toMatchObject({
      body: { kind: 'several', heading: '3 selected' },
    });
  });

  it('on Home is not shown, and neither Show inspector nor Hide inspector is offered', () => {
    expect(view(input())).toEqual({ kind: 'not-shown', why: 'nothing-to-inspect' });
    expect(isOffered(input())).toBe(false);
  });

  it('hidden by the user stays hidden on every tab with something to inspect', () => {
    const keys = {
      kind: 'keys',
      connection: local.id,
      database: 0,
      separator: ':',
      inspection: { selected: 1, emptyLine: '' },
    } as const;
    expect(view(input({ activeTab: ordersTab, nav: { inspectorHidden: true } }))).toEqual({
      kind: 'not-shown',
      why: 'hidden-by-user',
    });
    expect(view(input({ activeTab: keys, nav: { inspectorHidden: true } }))).toEqual({
      kind: 'not-shown',
      why: 'hidden-by-user',
    });
  });

  it('shows the sign that turns only after 200 ms of loading', () => {
    const loading = { ...ordersTab, inspection: { selected: 1, emptyLine: '', loadingSince: 0 } };
    expect(view(input({ activeTab: loading }))).toMatchObject({
      body: { kind: 'loading', delayMs: loadingSignDelayMs },
    });
    expect(loadingSignDelayMs).toBe(200);
  });

  it('shows the message of a read that failed, with Retry', () => {
    const failed = { ...ordersTab, inspection: { selected: 1, emptyLine: '', error: 'The server stopped answering.' } };
    expect(view(input({ activeTab: failed }))).toMatchObject({ body: { kind: 'error', retry: 'Retry' } });
  });
});
