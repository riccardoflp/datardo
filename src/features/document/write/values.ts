/**
 * The values of documents as the document area reads them: canonical Extended JSON (R5.5), where a value of a BSON type
 * is a wrapper (`{ $oid: "…" }`, `{ $numberLong: "7" }`) and a sub-document is any other object.
 */
import type { Json } from '../../../shared/engine-request';
import { formattedValue, isTypedValue, prettyWidth } from '../../aggregate/mongosh/format';
import { isRecord, type JsonRecord } from '../types';

/** Whether a value is a sub-document: an object that is not the wrapper of a BSON type. */
export function isDocumentValue(value: Json | undefined): value is JsonRecord {
  return isRecord(value) && !isTypedValue(value);
}

/** A value on one line in mongosh syntax: `7`, `ObjectId("65f1…")`, `{ city: "Rome" }`. */
export function oneLineText(value: Json): string {
  return formattedValue(value, { kind: 'one-line' });
}

/** A value in mongosh syntax as the inspector, the document tab and the editor of a cell show it (76 columns). */
export function prettyText(value: Json): string {
  return formattedValue(value, { kind: 'pretty', width: prettyWidth });
}

/**
 * A document in mongosh syntax with one field a line, indented by two spaces at each level, as the document tab, the
 * text of the inspector and the copy of **Duplicate…** write it (as Mongoster wrote them, whatever their width).
 */
export function documentText(document: Json): string {
  return formattedValue(document, { kind: 'pretty', width: 0 });
}
