/**
 * The order in which the steps of differences run (`structure.script`, rule 2): collections to create; collections to
 * create again; options and indexes; shard keys; views, each after the view it is on; search indexes; last, what is
 * only on the right. Within a group, by collection name. And the name of a difference in the script, the
 * confirmation and the notification: `orders index status_1`. Ported from Mongoster's `src/shared/structure.ts ›
 * orderForScript`, `diffTitle`.
 */
import { text } from '../text';
import type { StructureDifference } from '../types';

/** What a difference is about: `collection`, `view`, `time series`, `options`, `index status_1`, `shard key`. */
export function objectText(difference: StructureDifference): string {
  if (difference.object === 'collection') {
    return difference.collectionType === 'timeseries' ? text.objects.timeseries : text.objects.collection;
  }
  const object = text.objects[difference.object];
  return difference.name === undefined ? object : `${object} ${difference.name}`;
}
