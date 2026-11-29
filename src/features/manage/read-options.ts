/**
 * Feature: manage.read-options
 *
 * What MongoDB reports about one collection or view, as the core reads it (`core/features/src/manage/read_options.rs`):
 * whether it exists, its type, and its options, among them the definition of a view and the validation rules of a
 * collection. The options keep the canonical Extended JSON the engine gives, so that a date stays a date and a 32-bit
 * integer stays one when they are written back.
 */
import type { Json } from '../../shared/engine-request';
import { isDocument, type JsonDocument } from './types';

/** The types of what `listCollections` lists. */
export type CollectionType = 'collection' | 'view' | 'timeseries';

/** What `manage.read-options` gives: the collection or view with its options, or *not found*. */
export type CollectionOptions =
  | { readonly kind: 'not-found' }
  | { readonly kind: 'found'; readonly type: CollectionType; readonly options: JsonDocument };

/** The definition of a view. */
export interface ViewDefinition {
  readonly viewOn: string;
  readonly pipeline: readonly Json[];
}

/** The validation rules of a collection, with the level and the action the server applies when none is set. */
export interface ValidationRules {
  readonly validator: JsonDocument;
  readonly validationLevel: Json;
  readonly validationAction: Json;
}

/** Feature: manage.read-options — the definition of a view: `{ viewOn, pipeline }`, `pipeline` empty when absent. */
export function viewDefinition(options: JsonDocument): ViewDefinition {
  const viewOn = options['viewOn'];
  const pipeline = options['pipeline'];
  return { viewOn: typeof viewOn === 'string' ? viewOn : '', pipeline: Array.isArray(pipeline) ? pipeline : [] };
}

/** Whether a validator says nothing: missing, or `{}`. */
export function isNoRules(validator: Json | undefined): boolean {
  return validator === undefined || (isDocument(validator) && Object.keys(validator).length === 0);
}

/**
 * Feature: manage.read-options — the validation rules of a collection: `validationLevel` *strict* and
 * `validationAction` *error* when the server reports none; a missing validator is `{}`.
 */
export function validationRules(options: JsonDocument): ValidationRules {
  const validator = options['validator'];
  return {
    validator: isDocument(validator) ? validator : {},
    validationLevel: options['validationLevel'] ?? 'strict',
    validationAction: options['validationAction'] ?? 'error',
  };
}
