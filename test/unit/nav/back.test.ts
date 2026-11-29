import { describe, expect, it } from 'vitest';
import { destination } from '../../../src/features/nav/back';
import { view as scopeBar } from '../../../src/features/nav/scope-bar';
import { homePlace, initialNavState, type NavHistory, type NavPlace } from '../../../src/shared/state/nav';
import { input, local, staging } from './inputs';

const place = (name: string, more: Partial<NavPlace> = {}): NavPlace => ({
  shows: `collection:${name}`,
  path: `Local / shop / ${name}`,
  connection: local.id,
  ...more,
});
const orders = place('orders');
const users = place('users');
const products = place('products');

/** The history after visiting the places in this order, the last one shown. */
function visited(...places: NavPlace[]): NavHistory {
  return { places, index: places.length - 1 };
}

function back(history: NavHistory): NavHistory {
  const index = destination(history, 'back', [local, staging]);
  return index === undefined ? history : { ...history, index };
}

describe('nav.back', () => {
  it('after orders, users and Home, Back makes users active, Back again orders, Forward users', () => {
    let history = visited(orders, users, homePlace);
    history = back(history);
    expect(history.places[history.index]).toBe(users);
    history = back(history);
    expect(history.places[history.index]).toBe(orders);
    const forward = destination(history, 'forward', [local]);
    expect(forward === undefined ? undefined : history.places[forward]).toBe(users);
  });

  it('a change of section is a place: Back from Indexes shows Schema, then Documents', () => {
    let history = visited(
      place('orders', { section: 'Documents' }),
      place('orders', { section: 'Schema' }),
      place('orders', { section: 'Indexes' }),
    );
    history = back(history);
    expect(history.places[history.index]?.section).toBe('Schema');
    history = back(history);
    expect(history.places[history.index]?.section).toBe('Documents');
  });

  it('after orders, users, Back and then products, Forward is disabled', () => {
    expect(destination(visited(orders, products), 'forward', [local])).toBeUndefined();
  });

  it('right after Datardo starts, Back and Forward are both disabled', () => {
    const bar = scopeBar(input({ nav: initialNavState }));
    expect([bar.back.disabled, bar.forward.disabled]).toEqual([true, true]);
  });

  it('never stops on a place of a connection that was removed', () => {
    const ofStaging = place('accounts', { connection: staging.id, shows: 'collection:staging-accounts' });
    expect(destination(visited(orders, ofStaging, users), 'back', [local])).toBe(0);
  });
});
