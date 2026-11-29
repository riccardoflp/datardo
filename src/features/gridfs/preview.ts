/**
 * Feature: gridfs.preview
 *
 * What the preview of a file is, as the core reads it (`core/features/src/gridfs/preview.rs`): an image, a text, or
 * binary, read in two rounds, the files document and then the chunks a preview needs.
 */
import { type JsonRecord } from './types';

/** What the inspector shows of a file. */
export type Preview =
  | { readonly kind: 'gone'; readonly message: string }
  | { readonly kind: 'too-large'; readonly message: string }
  /** The whole image, its bytes as base64, to be shown as a picture of its type and nothing else. */
  | { readonly kind: 'image'; readonly contentType: string; readonly base64: string }
  /** A text, cut after the bytes read when the file has more; `note` says so. */
  | { readonly kind: 'text'; readonly text: string; readonly cut: boolean; readonly note?: string }
  /** The hex dump of the first 512 bytes, under its title. */
  | { readonly kind: 'binary'; readonly title: string; readonly hex: string; readonly cut: boolean };

/** What a round answers: the preview, or the files document to read the chunks of. */
export type PreviewRead =
  { readonly kind: 'preview'; readonly preview: Preview } | { readonly kind: 'chunks'; readonly file: JsonRecord };
