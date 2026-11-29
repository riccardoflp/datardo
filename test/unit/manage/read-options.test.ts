import { describe, expect, it } from 'vitest';
import { validationRules, viewDefinition, type CollectionOptions } from '../../../src/features/manage/read-options';
import { readOptions } from './harness';

function found(options: CollectionOptions): Extract<CollectionOptions, { kind: 'found' }> {
  if (options.kind !== 'found') {
    throw new Error('Expected a collection.');
  }
  return options;
}

describe('manage.read-options', () => {
  it('gives the definition of a view on orders with its $match', () => {
    const view = found(readOptions('view'));
    expect(view.type).toBe('view');
    expect(viewDefinition(view.options)).toEqual({ viewOn: 'orders', pipeline: [{ $match: { status: 'paid' } }] });
  });

  it('gives a pipeline that is an empty array when the server reports none', () => {
    expect(viewDefinition({ viewOn: 'orders' })).toEqual({ viewOn: 'orders', pipeline: [] });
  });

  it('gives validationLevel strict and validationAction error for a validator alone', () => {
    const rules = validationRules(found(readOptions('validator')).options);
    expect(rules.validationLevel).toBe('strict');
    expect(rules.validationAction).toBe('error');
    expect(validationRules({})).toEqual({ validator: {}, validationLevel: 'strict', validationAction: 'error' });
  });

  it('keeps a date inside a validator as a date', () => {
    const rules = validationRules(found(readOptions('validator')).options);
    expect(rules.validator['createdAt']).toEqual({ $gte: { $date: { $numberLong: '1704067200000' } } });
  });
});
