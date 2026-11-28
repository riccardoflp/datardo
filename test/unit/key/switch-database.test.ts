import { describe, expect, it } from 'vitest';
import { databaseList, plan } from '../../../src/features/key/switch-database';
import { view as treeRedis } from '../../../src/features/tree/redis';
import { inputOf, nodesOf } from '../tree/context';
import { cache, connected, keyContext, onDatabase, planOf } from './context';

const databases = { count: 16, keys: { '0': 1204, '3': 7 } };
const context = keyContext('key.switch-database', onDatabase());

describe('key.switch-database', () => {
  it('lists db0 to db15, with db0 · 1,204 keys and db1 · empty, and sends nothing', () => {
    const list = databaseList({ databases }, 0);
    expect(list).toHaveLength(16);
    expect(list.slice(0, 2).map((each) => each.label)).toEqual(['db0 · 1,204 keys', 'db1 · empty']);
    expect(list[0]?.present).toBe(true);
    const asked = plan(context, { args: { databases } });
    expect(asked).toMatchObject({ kind: 'ask', question: { title: 'Switch database' } });
  });

  it('opens a keys tab of db3, whose scan is that of database 3', () => {
    const switched = planOf(plan(context, { args: { databases }, database: '3' }));
    expect(switched.steps).toEqual([
      {
        kind: 'app',
        action: 'tab.open',
        args: { shows: { kind: 'keys', connection: cache.id, database: 3, separator: ':' }, background: false },
        text: 'open the keys tab of db3 on Cache local',
      },
    ]);
    // The scan of the tab is that of database 3: `core/features/src/key/switch_database.rs` reads the SCAN it sends.
  });

  it('leaves the tab of db0 on database 0: no command is sent to the open tabs', () => {
    const switched = planOf(plan(context, { args: { databases }, database: '3' }));
    expect(switched.steps.every((step) => step.kind === 'app')).toBe(true);
  });

  it('says This server has no db16 for a database it does not have', () => {
    expect(plan(context, { args: { databases }, database: '16' })).toEqual({
      kind: 'refuse',
      code: 'key.switch-database/out-of-range',
      message: 'This server has no db16: it has 16 databases, db0 to db15.',
    });
  });

  it('makes the keys tab of db3 active when it is open', () => {
    const open = { kind: 'keys', connection: cache.id, database: 3, separator: ':' } as const;
    const withTab = keyContext('key.switch-database', onDatabase(), connected(cache, '7.4.1', [open]));
    expect(planOf(plan(withTab, { args: { databases }, database: '3' })).steps).toEqual([
      expect.objectContaining({ action: 'tab.activate', args: { tab: 't1' } }),
    ]);
  });

  it('a database of the tree switches while the keys tab of another database is active', () => {
    const open = { kind: 'keys', connection: cache.id, database: 0, separator: ':' } as const;
    const base = inputOf({ connections: [cache] });
    const tabs = connected(cache, '7.4.1', [open]).tabs;
    const island = {
      redis: {
        databases: {
          kind: 'loaded' as const,
          value: {
            count: 16,
            databases: Array.from({ length: 16 }, (_, number) => ({ number, keys: 5, expires: 0, averageTtlMs: 0 })),
          },
        },
        scans: {},
      },
    };
    const clicks = (active: string | undefined) =>
      nodesOf(
        treeRedis(
          {
            ...base,
            island: { ...base.island, ...island },
            state: { ...base.state, tabs: { ...tabs, ...(active === undefined ? {} : { active: active as never }) } },
          },
          cache,
        ),
      ).map((node) => node.click?.element);
    expect(clicks('t1').slice(0, 2)).toEqual(['key.show@tree', 'key.switch-database@tree']);
    expect(clicks(undefined).slice(0, 2)).toEqual(['key.show@tree', 'key.show@tree']);
  });
});
