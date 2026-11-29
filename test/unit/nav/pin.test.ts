import { describe, expect, it } from 'vitest';
import { pinOfTab, textOfHex, hexOfText } from '../../../src/features/nav/pin';
import { view as scopeBar } from '../../../src/features/nav/scope-bar';
import type { Pin } from '../../../src/shared/state/nav';
import { cacheLocal, input, local, ordersTab } from './inputs';

const orders: Pin = { kind: 'collection', database: 'shop', collection: 'orders' };
const connections = [local, cacheLocal];

describe('nav.pin', () => {
  it('Pin on the collection tab of shop.orders pins orders', () => {
    expect(pinOfTab(ordersTab)).toEqual(orders);
  });

  it('the scope bar reads Unpin once it is pinned, Pin before', () => {
    const before = scopeBar(input({ connections, activeTab: ordersTab }));
    expect(before.pin?.label).toBe('Pin');
    const after = scopeBar(input({ connections, activeTab: ordersTab, nav: { pins: { local: [orders] } } }));
    expect(after.pin?.label).toBe('Unpin');
    expect(after.pin?.args).toMatchObject({ action: 'unpin', connection: 'local' });
  });

  it('keeps the pins of each connection apart', () => {
    const pins = { local: [orders], 'cache-local': [{ kind: 'namespace', database: 0, namespace: 'orders:' } as Pin] };
    const keysTab = { kind: 'keys', connection: cacheLocal.id, database: 0, separator: ':' } as const;
    const nav = input({ connections, activeTab: keysTab, nav: { pins } });
    expect(nav.nav.pins[cacheLocal.id]).toHaveLength(1);
    expect(nav.nav.pins[cacheLocal.id]?.[0]).toMatchObject({ namespace: 'orders:' });
  });

  it('is not offered on a database, on a document tab or on Home', () => {
    const databaseKeys = { kind: 'keys', connection: cacheLocal.id, database: 0, separator: ':' } as const;
    const document = {
      kind: 'document',
      connection: local.id,
      database: 'shop',
      collection: 'orders',
      id: '65f1…a2c',
    } as const;
    expect(pinOfTab(databaseKeys)).toBeUndefined();
    expect(pinOfTab(document)).toBeUndefined();
    expect(pinOfTab({ kind: 'app', page: 'home' })).toBeUndefined();
    expect(scopeBar(input({ connections, activeTab: document })).pin).toBeUndefined();
    expect(scopeBar(input({ connections })).pin).toBeUndefined();
  });

  it('keeps the bytes of a pinned key whose name is not text', () => {
    expect(textOfHex(hexOfText('orders:2026:42'))).toBe('orders:2026:42');
    expect(textOfHex('ff00')).toBe('\\xff\\x00');
  });
});
