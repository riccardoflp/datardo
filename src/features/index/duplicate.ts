/**
 * Feature: index.duplicate
 *
 * Opens the index dialog on a copy of an existing index without its name, to create a variant of it. `index.create`
 * does the write.
 */
import { editableDefinition } from './change-plan';
import type { IndexDefinition, IndexInfo } from './types';

/** Feature: index.duplicate — the definition of an index as `createIndex` takes it, without its name. */
export function copiedDefinition(index: IndexInfo): IndexDefinition {
  const { keys, options } = editableDefinition(index.name, index.key, index.options);
  const { name: _name, ...rest } = options;
  return { keys, options: rest };
}
