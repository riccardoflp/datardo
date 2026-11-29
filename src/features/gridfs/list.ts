/**
 * Feature: gridfs.list
 *
 * What the window keeps of reading a page of the files of a bucket: the arguments of the read (the filter, the sort,
 * the page counting from 0), the sort a bucket opens with, and which page to read again when the one shown is beyond
 * the end. The core reads the page and the number of files that match, with their bytes
 * (`core/features/src/gridfs/list.rs`).
 */
import type { Json } from '../../shared/engine-request';
import { type BucketRef, type GridFile } from './types';

/** A page has 100 files. */
export const pageFiles = 100;

/** What the files are sorted by. */
export type SortField = 'filename' | 'length' | 'uploadDate';

/** The sort of the page: by a column, descending or not. The page starts with the newest first. */
export interface FilesSort {
  readonly field: SortField;
  readonly descending: boolean;
}

/** The sort a page starts with: **Uploaded**, the newest first. */
export const startingSort: FilesSort = { field: 'uploadDate', descending: true };

/** What a page of files is read with. */
export interface ListArgs extends BucketRef {
  readonly filter: string;
  readonly sort: FilesSort;
  /** The page, counting from 0. */
  readonly page: number;
}

/** What the read returns: the files of the page, and the number and the bytes of all those that match. */
export interface FilesPage {
  readonly files: readonly GridFile[];
  readonly total: number;
  readonly bytes: number;
}

/** The arguments of a read, as the page sends them. */
export function listArgsJson(args: ListArgs): Json {
  return {
    connection: args.connection,
    database: args.database,
    bucket: args.bucket,
    filter: args.filter,
    sort: args.sort.field,
    descending: args.sort.descending,
    page: args.page,
  };
}

/** The last page that has files, counting from 0: the page shown when one beyond the end is asked for. */
export function lastPage(total: number): number {
  return Math.max(0, Math.ceil(total / pageFiles) - 1);
}

/** The page to read again when the one read is beyond the end (files were deleted meanwhile); `undefined` otherwise. */
export function pageToReadAgain(page: number, read: FilesPage): number | undefined {
  return read.files.length === 0 && page > 0 && read.total > 0 ? Math.min(page, lastPage(read.total)) : undefined;
}
