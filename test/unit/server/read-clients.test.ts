import { describe, expect, it } from 'vitest';
import { initialClientSort, view, type ClientsState } from '../../../src/features/server/clients';
import type { ServerClient } from '../../../src/features/server/read-clients';
import { cacheLocal, clientOf } from './context';

const line42 =
  'id=42 addr=10.0.0.7:52144 laddr=10.0.0.2:6379 fd=8 name=orders-api age=3600 idle=3 flags=b db=0 sub=0 psub=0 multi=-1 cmd=blpop user=app tot-mem=22298';

function shown(client: ServerClient, change: Partial<ClientsState> = {}): ReturnType<typeof view> {
  return view({
    connection: cacheLocal,
    clients: { kind: 'read', value: [client] },
    filter: '',
    idleAtMost: '',
    sort: initialClientSort,
    disconnecting: [],
    ...change,
  });
}

describe('server.read-clients', () => {
  it('name= gives an empty name, shown as —', () => {
    const client = clientOf('id=7 addr=10.0.0.8:1 name= age=1 idle=1 flags=N db=0 cmd=ping');
    expect(shown(client).table?.rows[0]?.name).toBe('—');
  });

  it('a field not known (io-thread=1) is kept for the inspector island and is in no column', () => {
    const view = shown(clientOf(`${line42} io-thread=1`), { selected: '42' });
    expect(view.inspector?.fields).toContainEqual(['io-thread', '1']);
    expect(view.table?.columns.map((column) => column.column)).not.toContain('io-thread');
  });
});
