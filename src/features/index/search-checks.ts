/**
 * Feature: index.search-checks
 *
 * What the window keeps of the checks of a search index: the name each type of search index gets when none is typed,
 * and the type a definition is of. The core makes the checks before sending one, and says a refusal of the server
 * (`core/features/src/index/search_checks.rs`).
 */
import { isDocument, type SearchIndexType } from './types';

/** The name an index gets when none is typed, by type. */
export const defaultSearchNames: Readonly<Record<SearchIndexType, string>> = {
  search: 'default',
  vectorSearch: 'vector_index',
};

/** Feature: index.search-checks — the type of a definition by its shape; `undefined` when it has neither. */
export function definitionType(definition: unknown): SearchIndexType | undefined {
  if (!isDocument(definition)) {
    return undefined;
  }
  if (isDocument(definition['mappings'])) {
    return 'search';
  }
  return Array.isArray(definition['fields']) ? 'vectorSearch' : undefined;
}
