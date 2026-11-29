/**
 * Feature: index.create-search
 *
 * What the window keeps of creating an Atlas Search or Vector Search index: whether a value is a type of search
 * index. The core creates it (`core/features/src/index/create_search.rs`).
 */
import { type SearchIndexType } from './types';

/** Whether a value is one of the two types of search index. */
export function isSearchType(value: unknown): value is SearchIndexType {
  return value === 'search' || value === 'vectorSearch';
}
