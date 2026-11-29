import { describe, expect, it } from 'vitest';
import { view as columnsView } from '../../../src/features/table/columns';
import { columnsOfDocuments, expandableBelow, columnByKey } from '../../../src/features/table/detect-columns';
import { arrangedColumns, columnWidth } from '../../../src/features/table/layout';
import { documentOf, leafKeys, leafNames, people } from './people';
import { BSON } from 'mongodb';

describe('table.detect-columns', () => {
  it('gives the columns of each worked example, in order', () => {
    expect(leafNames(columnsOfDocuments(people, []))).toEqual([
      '_id',
      'name',
      'address ▸',
      'items ▸[]',
      'tags',
      'email',
    ]);
    expect(leafNames(columnsOfDocuments(people, ['address']))).toEqual([
      '_id',
      'name',
      'address.city',
      'address.zip',
      'address.geo ▸',
      'items ▸[]',
      'tags',
      'email',
    ]);
    expect(leafNames(columnsOfDocuments(people, ['address', 'address.geo']))).toEqual([
      '_id',
      'name',
      'address.city',
      'address.zip',
      'address.geo.lat',
      'address.geo.lng',
      'items ▸[]',
      'tags',
      'email',
    ]);
    expect(leafNames(columnsOfDocuments(people, ['items']))).toEqual([
      '_id',
      'name',
      'address ▸',
      'items.sku',
      'items.qty',
      'items.options ▸',
      'items.parts',
      'tags',
      'email',
    ]);
    expect(leafNames(columnsOfDocuments(people, ['name', 'tags']))).toEqual([
      '_id',
      'name',
      'address ▸',
      'items ▸[]',
      'tags',
      'email',
    ]);
  });

  it('has no email column in a page without the second document', () => {
    expect(leafKeys(columnsOfDocuments([people[0]!, people[2]!], []))).not.toContain('email');
  });

  it('does not expand {}, [], an array of numbers, an ObjectId or a date; gives nothing for no documents', () => {
    const documents = [
      documentOf({ a: {}, b: [], c: [1, 2], d: new BSON.ObjectId('65f1c0de65f1c0de65f1c0de'), e: new Date(0) }),
    ];
    expect(leafNames(columnsOfDocuments(documents, ['a', 'b', 'c', 'd', 'e']))).toEqual(['a', 'b', 'c', 'd', 'e']);
    expect(columnsOfDocuments([], [])).toEqual([]);
  });

  it('expands all levels below a column of the page', () => {
    const address = columnByKey(columnsOfDocuments(people, []), 'address')!;
    expect(expandableBelow(people, address)).toEqual(['address', 'address.geo']);
    const items = columnByKey(columnsOfDocuments(people, []), 'items')!;
    expect(expandableBelow(people, items)).toEqual(['items', 'items.options']);
  });
});

const addressExpanded = columnsOfDocuments(people, ['address']);

describe('table.layout', () => {
  it('gives the natural leaves for an empty layout', () => {
    const arranged = arrangedColumns(addressExpanded, {});
    expect(leafKeys(arranged.columns)).toEqual([
      '_id',
      'name',
      'address.city',
      'address.zip',
      'address.geo',
      'items',
      'tags',
      'email',
    ]);
    expect(arranged.pinned).toBe(0);
  });

  it('hides, pins and orders as the worked example says', () => {
    const arranged = arrangedColumns(addressExpanded, {
      hidden: ['name', 'address.zip'],
      pinned: ['tags'],
      order: ['email', '_id'],
    });
    expect(leafKeys(arranged.columns)).toEqual(['tags', 'email', '_id', 'address.city', 'address.geo', 'items']);
    expect(arranged.pinned).toBe(1);
  });

  it('keeps a hidden key no column has; removes a group whose children are all hidden; widths are at least 40', () => {
    expect(leafKeys(arrangedColumns(addressExpanded, { hidden: ['phone'] }).columns)).toHaveLength(8);
    const hidden = arrangedColumns(addressExpanded, { hidden: ['address.city', 'address.zip', 'address.geo'] });
    expect(hidden.columns.map((node) => node.key)).not.toContain('address');
    expect(columnWidth({ widths: { name: 10 } }, 'name')).toBe(40);
    expect(columnWidth({}, 'name')).toBeUndefined();
  });
});

describe('table.columns', () => {
  it('reads Columns (2 hidden) with two columns of the page hidden, and Columns with none', () => {
    const columns = columnsOfDocuments(people, []);
    expect(columnsView({ columns, layout: { hidden: ['email', 'tags'] }, search: '' }).button.label).toBe(
      'Columns (2 hidden)',
    );
    expect(columnsView({ columns, layout: {}, search: '' }).button.label).toBe('Columns');
  });

  it('leaves address and city for the search ci, and rows cannot be dragged while searching', () => {
    const shown = columnsView({ columns: addressExpanded, layout: {}, search: 'ci' });
    expect(shown.rows.map((row) => row.key)).toEqual(['address', 'address.city']);
    expect(shown.rows[1]).toMatchObject({ name: 'city', depth: 1 });
    expect(shown.draggable).toBe(false);
  });

  it('lists hidden columns of the page unticked, not those absent from it, and says No columns', () => {
    const shown = columnsView({ columns: addressExpanded, layout: { hidden: ['name', 'phone'] }, search: '' });
    expect(shown.rows.find((row) => row.key === 'name')?.shown).toBe(false);
    expect(shown.rows.some((row) => row.key === 'phone')).toBe(false);
    expect(columnsView({ columns: [], layout: {}, search: '' }).empty).toBe('No columns');
  });
});
