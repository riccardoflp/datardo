/**
 * What the window draws the index dialog (`index.dialog`) and the search index dialog (`index.search-dialog`) with,
 * from the questions the core asks through them: the collection, the definition it opens on, the index being changed,
 * and the indexes read for the note (`index.list`).
 */
import type { Question } from '../../../shared/question';
import { openDialog, type IndexDialogState } from '../dialog';
import type { EditedSearchIndex } from '../search-dialog';
import { isDocument, type IndexDefinition, type IndexList } from '../types';

/** What the window draws the index dialog of a question with. */
export interface DialogAbout {
  readonly connection: string;
  readonly database: string;
  readonly collection: string;
  /** The definition the dialog opens on: suggested keys, a copy, or the index being changed. */
  readonly definition?: IndexDefinition;
  /** The name of the index being changed; absent when creating one. */
  readonly editing?: string;
  readonly list?: IndexList;
}

/** What a question gave the window to draw the index dialog; `undefined` when it is not this dialog's. */
export function dialogAboutOf(question: Question): DialogAbout | undefined {
  const about = question.about;
  if (question.element !== 'index.dialog@dialog' || !isDocument(about)) {
    return undefined;
  }
  const { connection, database, collection } = about;
  return typeof connection === 'string' && typeof database === 'string' && typeof collection === 'string'
    ? (about as unknown as DialogAbout)
    : undefined;
}

/** What the window draws the search index dialog of a question with. */
export interface SearchDialogAbout {
  readonly connection: string;
  readonly database: string;
  readonly collection: string;
  readonly editing?: EditedSearchIndex;
}

/** What a question gave the window to draw the search index dialog; `undefined` when it is not this dialog's. */
export function searchDialogAboutOf(question: Question): SearchDialogAbout | undefined {
  const about = question.about;
  if (question.element !== 'index.search-dialog@dialog' || !isDocument(about)) {
    return undefined;
  }
  const { connection, database, collection } = about;
  return typeof connection === 'string' && typeof database === 'string' && typeof collection === 'string'
    ? (about as unknown as SearchDialogAbout)
    : undefined;
}

/** The dialog a question opens: on the definition it was given, or on the index being changed. */
export function dialogOfQuestion(about: DialogAbout): IndexDialogState {
  const definition = about.definition ?? { keys: {}, options: {} };
  return openDialog({
    collection: about.collection,
    ...(about.editing === undefined ? { definition } : { editing: { name: about.editing, definition } }),
    ...(about.list === undefined ? {} : { list: about.list }),
  });
}
