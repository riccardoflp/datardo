/**
 * Feature: schema.filter-from-value
 *
 * A click on a value, a bar of a histogram or a type in the Schema section adds a condition on that field to the
 * filter of the query bar, and the sample is read again. The feature runs in the core
 * (`core/features/src/schema/filter_from_value.rs`); the window keeps what a click sends ({@link SchemaClick}).
 */
import type { Json } from '../../shared/engine-request';
import type { BsonType } from './types';

/** What was clicked: a value, a bar of a histogram (its bounds, as values of the type), or a type. */
export type SchemaClick =
  | { readonly kind: 'value'; readonly value: Json }
  | { readonly kind: 'range'; readonly from: Json; readonly to: Json }
  | { readonly kind: 'type'; readonly type: BsonType };
