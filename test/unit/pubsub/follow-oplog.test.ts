import { describe, expect, it } from 'vitest';
import { noPrefixNotice, oplogLinkOf } from '../../../src/features/pubsub/follow-oplog';
import type { ConnectionView } from '../../../src/shared/connection';
import { connectionId } from '../../../src/shared/ids';
import { appLink, cacheLocal, local } from './context';

describe('pubsub.follow-oplog', () => {
  it('reads the link of Local: its prefix app: and its namespace tenant1', () => {
    expect(oplogLinkOf(local)).toEqual(appLink);
  });

  it('shows the sentence about the prefix with an empty prefix', () => {
    const bare = { ...local, oplog: { prefix: '', namespaces: [] } };
    expect(noPrefixNotice(bare, cacheLocal)).toBe(
      'Local has no channel prefix: the pattern * receives every message of Cache local, not only the events of redis-oplog.',
    );
    expect(noPrefixNotice(local, cacheLocal)).toBeUndefined();
  });

  it('has no link on a MongoDB connection with no linked connection', () => {
    const { publishesTo: _none, ...rest } = local;
    const unlinked: ConnectionView = { ...rest, id: connectionId('c-alone'), name: 'Alone' };
    expect(oplogLinkOf(unlinked)).toBeUndefined();
  });
});
