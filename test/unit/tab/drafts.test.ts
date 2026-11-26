/**
 * The drafts of document tabs: the tab of a new document opened with the text of the insert dialog, the draft kept
 * while the text differs from the document as loaded (`tab.restore` with `{ tab, draft }`), and **Save** of the
 * question of `tab.close`, which saves the document through its own feature.
 */
import { describe, expect, it } from 'vitest';
import { readTabShows } from '../../../src/features/tab/types';
import { targetKey } from '../../../src/features/tab/same-target';
import { tabTitle } from '../../../src/features/tab/title';
import type { TabShows } from '../../../src/shared/state/tabs';
import { document, local } from './harness';

const newDocument: TabShows = {
  kind: 'document',
  connection: local.id,
  database: 'shop',
  collection: 'orders',
  id: 'New document 1',
  newDocument: 1,
};

describe('tab.open', () => {
  it('tells two new documents apart, and keeps the view of a document of a view', () => {
    expect(targetKey(newDocument)).not.toBe(targetKey({ ...newDocument, newDocument: 2 }));
    const read = readTabShows({ ...document('7', '{"$numberInt":"7"}'), view: true });
    expect(read).toMatchObject({ kind: 'document', id: '7', view: true });
    expect(readTabShows({ ...newDocument })).toMatchObject({ newDocument: 1 });
  });

  it('titles the tab of a new document orders · New document 1, never cut', () => {
    expect(tabTitle(newDocument, [newDocument]).text).toBe('orders · New document 1');
  });
});
