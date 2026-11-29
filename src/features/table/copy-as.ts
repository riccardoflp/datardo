/**
 * Feature: table.copy-as
 *
 * Copies the document of a row, or the selected documents, to the clipboard in one of several formats, to paste them
 * into a query, a playground, the insert dialog, a file or another tool. It writes nothing.
 */
import { oneDocumentFormats, severalDocumentsFormats, type CopyFormat } from './copy-text';
import { text } from './text';

/** The formats offered for a number of documents, with their labels and descriptions, in the order of the menu. */
export function formatsFor(
  count: number,
): readonly { readonly format: CopyFormat; readonly label: string; readonly description: string }[] {
  if (count > 1) {
    return severalDocumentsFormats.map((format) => ({ format, ...text.formats.several[format] }));
  }
  return oneDocumentFormats.map((format) => ({ format, ...text.formats.one[format as keyof typeof text.formats.one] }));
}
