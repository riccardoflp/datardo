/**
 * Feature: watch.enable-pre-images
 *
 * Turns on, for the watched collection, the option that makes MongoDB keep the document before each change:
 * `db.getSiblingDB("shop").runCommand({ collMod: "orders", changeStreamPreAndPostImages: { enabled: true } })`, after
 * a confirmation; the core runs it (`core/features/src/watch/enable_pre_images.rs`). An error of the server is shown
 * as *Pre-images not enabled: `<message>`* ({@link preImagesFailed}).
 */
import { errorFacts } from '../history/oplog-window';
import { preImagesText } from './text';

/** What the page says when the server refused: *Pre-images not enabled: `<the server's message>`*. */
export function preImagesFailed(error: unknown): string {
  return preImagesText.failed(errorFacts(error).text);
}
