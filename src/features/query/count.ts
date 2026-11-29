/**
 * Feature: query.count
 *
 * Says how many documents the query matches, so that the paging and the status line can show *1–50 of 1,204*: the
 * count the collection keeps of itself for an empty filter on a collection, an exact count otherwise or on a click.
 */

/** What the query runs on: a collection keeps a count of itself, a view and a time series collection do not. */
export type CountedKind = 'collection' | 'view' | 'timeseries';

/** A total: how many documents, and whether it is the estimate a collection keeps of itself; or why it is not known. */
export type Count = { readonly count: number; readonly estimated: boolean } | { readonly failure: string };

/** A count as the paging writes it: `1,204`. */
export function countWritten(count: number): string {
  return String(count).replace(/\B(?=(\d{3})+(?!\d))/g, ',');
}
