import { describe, expect, it } from 'vitest';
import { versionDiff } from '../../../src/features/history/diff';
import { ownWrites } from '../../../src/features/history/own-writes';
import type { DocumentWrite, JsonObject } from '../../../src/features/history/types';
import { unknownValue } from '../../../src/features/history/types';
import { updateChanges, updateChangesText } from '../../../src/features/history/update-changes';
import { documentHistory } from '../../../src/features/history/versions';
import type { Json } from '../../../src/shared/engine-request';
import { recordedId, recordedWrites } from './recorded';

const int = (value: number): Json => ({ $numberInt: String(value) });

function write(overrides: Partial<DocumentWrite> & Pick<DocumentWrite, 'op' | 'o'>): DocumentWrite {
  return { t: 100, i: 1, position: -1, ...overrides };
}

function changesOf(o: JsonObject): string {
  const changes = updateChanges(o);
  return changes === undefined ? '' : updateChangesText(changes);
}

describe('history.update-changes', () => {
  it('reads the fields an update set and unset, and the arrays it resized', () => {
    expect(changesOf({ $v: int(2), diff: { d: { note: false }, u: { status: 'paid' } } })).toBe(
      'set status · unset note',
    );
    expect(changesOf({ $v: int(2), diff: { sitems: { a: true, l: int(2) } } })).toBe('resized items to 2');
    expect(
      changesOf({
        $v: int(2),
        diff: { i: { address: { city: 'Rome' } }, sitems: { a: true, s1: { u: { qty: int(5) } } } },
      }),
    ).toBe('set address, items.1.qty');
  });

  it('reads the update operators of the oldest servers, and says when nothing changed', () => {
    expect(changesOf({ $set: { status: 'paid' }, $unset: { note: true } })).toBe('set status · unset note');
    expect(changesOf({ $v: int(2), diff: {} })).toBe('no change');
  });
});

describe('history.versions', () => {
  it('rebuilds every version from the insert, all exact, the last no document', () => {
    const history = documentHistory(recordedWrites(), undefined);
    expect(history.versions.map((each) => each.state)).toEqual([
      'exact',
      'exact',
      'exact',
      'exact',
      'exact',
      'exact',
      'absent',
    ]);
    expect(history.before.state).toBe('absent');
    expect(history.conflict).toBe(false);
    expect(history.versions[1]?.document).toMatchObject({ status: 'paid' });
    expect(history.versions[1]?.document).not.toHaveProperty('note');
    expect(history.versions[3]?.document?.['items']).toHaveLength(2);
    expect(history.versions[4]?.document).toEqual({
      _id: recordedId,
      status: 'replaced',
      qty: { $numberDouble: '1.0' },
    });
  });

  it('marks partial the versions before the replacement when the insert is no longer in the oplog', () => {
    const writes = recordedWrites().filter((each) => each.op !== 'i' && each.op !== 'd');
    const current = { _id: recordedId, status: 'shipped', qty: { $numberDouble: '1.0' } };
    const history = documentHistory(writes, current);
    const states = history.versions.map((each) => each.state);
    expect(states.slice(-2)).toEqual(['exact', 'exact']);
    expect(states.slice(0, 3).every((state) => state === 'partial' || state === 'unknown')).toBe(true);
  });

  it('says why an update does not fit the version before', () => {
    const writes = [
      write({ t: 1, op: 'i', o: { _id: int(7), a: int(1) } }),
      write({ t: 2, op: 'd', o: { _id: int(7) } }),
      write({ t: 3, op: 'u', o: { $v: int(2), diff: { u: { a: int(2) } } }, o2: { _id: int(7) } }),
    ];
    expect(documentHistory(writes, undefined).versions[2]?.mismatch).toBe('An update of a document that was deleted');
  });

  /** A document read as the window reads it from the core: `__proto__` in the text is a field of its own. */
  const parsed = (text: string): JsonObject => JSON.parse(text) as JsonObject;
  const pollutedKeys = (): readonly string[] =>
    ['polluted', 'p'].filter((key) => key in Object.prototype || key in ({} as object));

  it('sets __proto__.polluted and constructor.prototype.polluted as fields of the version, and pollutes nothing', () => {
    const after = parsed(
      '{"_id":{"$numberInt":"1"},"__proto__":{"polluted":"x"},"constructor":{"prototype":{"polluted":"y"}}}',
    );
    const writes = [
      write({ t: 1, op: 'i', o: { _id: int(1) } }),
      write({
        t: 2,
        op: 'u',
        o: { $set: { '__proto__.polluted': 'x', 'constructor.prototype.polluted': 'y' } },
        o2: { _id: int(1) },
      }),
    ];
    const history = documentHistory(writes, after);
    expect(history.conflict).toBe(false);
    expect(history.versions[1]?.state).toBe('exact');
    expect(JSON.stringify(history.versions[1]?.document)).toBe(JSON.stringify(after));
    expect(Object.hasOwn(history.versions[1]?.document ?? {}, '__proto__')).toBe(true);
    expect(pollutedKeys()).toEqual([]);
    expect(({} as Record<string, unknown>)['polluted']).toBeUndefined();
  });

  it('applies and reverts a diff of the fields __proto__, toString and constructor as fields of the document', () => {
    const before = parsed(
      '{"_id":{"$numberInt":"1"},"__proto__":{"p":{"$numberInt":"1"}},"toString":{"$numberInt":"2"}}',
    );
    const after = parsed(
      '{"_id":{"$numberInt":"1"},"__proto__":{"p":{"$numberInt":"2"}},"constructor":{"$numberInt":"3"}}',
    );
    const diff = parsed(
      '{"s__proto__":{"u":{"p":{"$numberInt":"2"}}},"d":{"toString":false},"i":{"constructor":{"$numberInt":"3"}}}',
    );
    const update = write({ t: 2, op: 'u', o: { $v: int(2), diff }, o2: { _id: int(1) } });
    const forwards = documentHistory([write({ t: 1, op: 'i', o: before }), update], after);
    expect(forwards.conflict).toBe(false);
    expect(forwards.versions[1]?.state).toBe('exact');
    expect(JSON.stringify(forwards.versions[1]?.document)).toBe(JSON.stringify(after));
    // Going back from the document after it: the field p of __proto__ is not known.
    const backwards = documentHistory([update], after);
    expect(backwards.before.state).toBe('partial');
    expect(backwards.before.unknown).toContain('__proto__.p');
    // On { _id: 1 } the diff deletes a toString the document doesn't have, and changes inside a __proto__ it doesn't
    // have either: each is said, never taken for what the object inherits.
    const insertOfId = write({ t: 1, op: 'i', o: { _id: int(1) } });
    const missing = documentHistory([insertOfId, update], undefined);
    expect(missing.versions[1]?.mismatch).toBe("The diff changes toString, which the document doesn't have");
    expect(missing.versions[1]?.state).not.toBe('exact');
    const inside = write({
      ...update,
      o: { $v: int(2), diff: parsed('{"s__proto__":{"u":{"p":{"$numberInt":"2"}}}}') },
    });
    const missingInside = documentHistory([insertOfId, inside], undefined);
    expect(missingInside.versions[1]?.mismatch).toBe("The diff changes __proto__, which the document doesn't have");
    expect(missingInside.versions[1]?.state).not.toBe('exact');
    expect(pollutedKeys()).toEqual([]);
  });

  it('rebuilds an insert, a $set of __proto__.polluted and its $unset as three versions, polluting nothing', () => {
    const writes = [
      write({ t: 1, op: 'i', o: { _id: int(1) } }),
      write({ t: 2, op: 'u', o: { $set: { '__proto__.polluted': 'x' } }, o2: { _id: int(1) } }),
      write({ t: 3, op: 'u', o: { $unset: { '__proto__.polluted': true } }, o2: { _id: int(1) } }),
    ];
    const history = documentHistory(writes, parsed('{"_id":{"$numberInt":"1"},"__proto__":{}}'));
    expect(history.versions.map((each) => each.state)).toEqual(['exact', 'exact', 'exact']);
    expect(JSON.stringify(history.versions[1]?.document)).toBe(
      '{"_id":{"$numberInt":"1"},"__proto__":{"polluted":"x"}}',
    );
    expect(JSON.stringify(history.versions[2]?.document)).toBe('{"_id":{"$numberInt":"1"},"__proto__":{}}');
    expect(history.versions[1]?.diff.map((row) => row.path)).toEqual(['__proto__']);
    expect(pollutedKeys()).toEqual([]);
  });
});

describe('history.diff', () => {
  const doc = (document: JsonObject) => ({ kind: 'document', document }) as const;

  it('gives the fields added, removed and changed, with ? for what is not known', () => {
    const rows = versionDiff(
      doc({ _id: int(7), a: int(1), b: 'x', c: unknownValue }),
      doc({ _id: int(7), a: int(2), c: 'y', d: true }),
    );
    expect(rows.map((row) => row.path)).toEqual(['a', 'b', 'c', 'd']);
    expect(rows.find((row) => row.path === 'b')?.after).toBeUndefined();
    expect(rows.find((row) => row.path === 'c')?.before).toEqual({ kind: 'unknown' });
  });

  it('says the two types when values look the same', () => {
    const rows = versionDiff(doc({ qty: int(1) }), doc({ qty: { $numberDouble: '1.0' } }));
    expect(rows).toEqual([
      {
        path: 'qty',
        before: { kind: 'value', value: int(1) },
        after: { kind: 'value', value: { $numberDouble: '1.0' } },
        types: ['int', 'double'],
      },
    ]);
  });

  it('gives the rows of each example of the card', () => {
    const paths = (before: Parameters<typeof versionDiff>[0], after: Parameters<typeof versionDiff>[1]) =>
      versionDiff(before, after).map((row) => row.path);
    expect(paths({ kind: 'absent' }, doc({ _id: int(1), a: int(1) }))).toEqual(['_id', 'a']);
    expect(paths(doc({ _id: int(1), a: int(1) }), { kind: 'absent' })).toEqual(['_id', 'a']);
    expect(paths({ kind: 'unknown' }, doc({ _id: int(1), a: int(5) }))).toEqual(['_id', 'a']);
    expect(paths(doc({ _id: int(1) }), { kind: 'unknown' })).toEqual([]);
    expect(paths(doc({ _id: int(1), a: int(1), b: int(2) }), doc({ _id: int(1), b: int(2), a: int(1) }))).toEqual([]);
    expect(paths(doc({ _id: int(1), tags: ['a'] }), doc({ _id: int(1), tags: ['a', 'b'] }))).toEqual(['tags']);
    const unknownBoth = doc({ _id: int(1), status: unknownValue, qty: unknownValue, note: unknownValue });
    expect(paths(unknownBoth, doc({ _id: int(1), status: 'paid', qty: unknownValue, note: unknownValue }))).toEqual([
      'status',
    ]);
    expect(
      paths(doc({ _id: int(1), qty: unknownValue, note: unknownValue }), doc({ _id: int(1), qty: int(3) })),
    ).toEqual(['qty', 'note']);
  });

  it('walks arrays of the same length element by element, and stops at 200 rows', () => {
    const items = (qty: number) => [{ qty: int(1) }, { qty: int(1) }, { qty: int(qty) }];
    expect(versionDiff(doc({ items: items(1) }), doc({ items: items(2) })).map((row) => row.path)).toEqual([
      'items.2.qty',
    ]);
    const many = (value: number) =>
      Object.fromEntries(Array.from({ length: 300 }, (_, index) => [`f${String(index)}`, int(value)]));
    expect(versionDiff(doc(many(1)), doc(many(2)))).toHaveLength(200);
  });
});

describe('history.own-writes', () => {
  it('matches the writes with the operations of the undo history nearest in time that did the same', () => {
    const history = documentHistory(recordedWrites(), undefined);
    const update = history.versions[1];
    const wall = update?.write.wall ?? 0;
    const titles = ownWrites(history.versions, [
      { title: 'Edit status of 65f1c0de', time: wall + 2000, did: 'updated' },
      { title: 'Delete a document', time: wall - 10 * 60_000, did: 'deleted' },
    ]);
    expect(titles.get(update?.key ?? '')).toBe('Edit status of 65f1c0de');
    expect([...titles.values()]).toEqual(['Edit status of 65f1c0de']);
  });
});
