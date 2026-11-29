/**
 * The text of the value area, word for word from its cards (R10.1): the messages of refusals, the questions and
 * confirmations, the notifications, and what the views say. Names are given already written as text (`nameText`).
 */
import { groupThousands } from '../../shared/text-units';
import type { ValueType } from './types';

/** How many of something, in the singular for one: `1 field`, `12 fields`. */
export function counted(count: number, one: string, many: string): string {
  return `${groupThousands(count)} ${count === 1 ? one : many}`;
}

/** The unit each type counts its items in, singular and plural. */
export const itemWords: Readonly<Record<ValueType, readonly [string, string]>> = {
  string: ['byte', 'bytes'],
  hash: ['field', 'fields'],
  list: ['element', 'elements'],
  set: ['member', 'members'],
  zset: ['member', 'members'],
  stream: ['entry', 'entries'],
};

/** A type as the messages name it, with its article: `a hash`, `a sorted set`, `a ReJSON-RL`. */
export function typeWithArticle(type: string): string {
  const word = type === 'zset' ? 'sorted set' : type;
  return `a ${word}`;
}

/** What every write of the area says before it writes. */
export const checkText = {
  readOnly: (connection: string): string => `The connection ${connection} is read-only.`,
  gone: (key: string): string => `The key ${key} no longer exists: it was deleted or it expired.`,
  typeChanged: (key: string, now: string, was: string): string =>
    `${key} is now ${typeWithArticle(now)}: it was ${typeWithArticle(was)} when this tab read it. Refresh to see it.`,
  typeChangedNotice: (key: string, now: string, was: string): string =>
    `${key} is now ${typeWithArticle(now)}: it was ${typeWithArticle(was)} when this tab read it.`,
  allItems: (key: string, many: string): string => `They are all the ${many} of ${key}: the key is deleted with them.`,
  noneLeft: (key: string, many: string): string => `${key} has no ${many} left: the key was deleted.`,
  nothingChanged: 'Nothing to save: the value is as it was.',
};

/** The texts of the reads. */
export const readText = {
  firstPartOf: (part: string, whole: string): string => `Showing the first ${part} of ${whole}.`,
  firstOfCompact: (part: string, whole: string): string => `First ${part} of ${whole}.`,
  changedWhileRead: 'The value changed while it was read: loaded again.',
  tooLargeToEdit: (size: string): string => `This value is ${size}: Datardo edits strings of up to 16 MB.`,
  found: (found: string, total: string): string => `${found} found of ${total}`,
  firstItems: (shownCount: number, total: string): string => `First ${groupThousands(shownCount)} of ${total}.`,
  inScores: (found: number, total: number): string =>
    `${counted(found, 'member', 'members')} of ${groupThousands(total)}`,
};

/** The texts of the writes to strings and hashes. */
export const hashText = {
  saveTitle: (key: string): string => `Edit ${key}`,
  saved: (key: string): string => `Saved ${key}.`,
  overwriteString: (key: string): string => `${key} was changed in the database after it was loaded. Overwrite it?`,
  overwrite: 'Overwrite',
  createAgain: (key: string): string => `The key ${key} no longer exists. Create it again?`,
  createAgainDetail: 'It is created without an expiry.',
  createAgainButton: 'Create again',
  notSaved: 'Not saved: the value changed in the database.',
  noKeepTtl: 'This server does not support SET with KEEPTTL: saving would remove the expiry.',
  addFieldTitle: (field: string, key: string): string => `Add field ${field} to ${key}`,
  addedField: (field: string, key: string): string => `Added the field ${field} to ${key}.`,
  fieldExists: (key: string, field: string): string =>
    `${key} already has a field named ${field}: edit its value instead.`,
  addFieldForm: (key: string): string => `Add a field to ${key}`,
  fieldAs: 'Field as',
  valueAs: 'Value as',
  editFieldTitle: (field: string, key: string): string => `Edit field ${field} of ${key}`,
  savedField: (field: string, key: string): string => `Saved the field ${field} of ${key}.`,
  fieldChanged: (field: string, key: string, now: string): string =>
    `${field} of ${key} was changed to ${now} in the database after it was loaded. Overwrite it?`,
  fieldRemoved: (field: string, key: string): string =>
    `${field} of ${key} was removed in the database after it was loaded. Overwrite it?`,
  renameTitle: (from: string, to: string, key: string): string => `Rename field ${from} to ${to} of ${key}`,
  renamed: (from: string, to: string): string => `Renamed the field ${from} to ${to}.`,
  nameExists: (key: string, field: string): string => `${key} already has a field named ${field}.`,
  fieldGone: (field: string, key: string): string => `The field ${field} is no longer in ${key}.`,
};

/** The texts of the writes to sets and sorted sets. */
export const memberText = {
  addForm: (key: string): string => `Add a member to ${key}`,
  memberAs: 'Member as',
  addTitle: (member: string, key: string): string => `Add member ${member} to ${key}`,
  added: (member: string, key: string): string => `Added the member ${member} to ${key}.`,
  exists: (member: string, key: string): string => `${member} is already a member of ${key}.`,
  scoredExists: (member: string, key: string, score: string): string =>
    `${member} is already a member of ${key}, with the score ${score}: change its score instead.`,
  score: 'Enter a number, inf or -inf.',
  scoreTitle: (member: string, key: string): string => `Change score of ${member} in ${key}`,
  savedScore: (member: string, key: string): string => `Saved the score of ${member} in ${key}.`,
  scoreChanged: (member: string, key: string, now: string): string =>
    `The score of ${member} in ${key} was changed to ${now} in the database after it was loaded. Overwrite it?`,
  memberGone: (member: string, key: string): string => `${member} is no longer a member of ${key}.`,
  notSavedScore: 'Not saved: the score changed in the database.',
};

/** The texts of the views: `value.show`, `value.item-editor`, `value.stream-groups`. */
export const viewText = {
  moduleType: (type: string): string => `Datardo does not show values of the type ${type} yet.`,
  openConsole: 'Open the console',
  closeTab: 'Close tab',
  reload: 'Reload',
  retry: 'Retry',
  refresh: 'Refresh',
  openInTab: 'Open in a tab',
  loadMore: 'Load more',
  loadWhole: 'Load the whole value',
  emptyString: 'Empty string.',
  noEntries: 'No entries.',
  noMatch: (many: string, pattern: string): string => `No ${many} match ${pattern}.`,
  sortedAmong: (count: number, many: string): string => `Sorted among the ${String(count)} ${many} loaded.`,
  nothingSelected: 'Nothing selected',
  selectRow: 'Select a row to see its value here.',
  memberFixed: 'A member cannot be changed: remove it and add another.',
  entryFixed: 'An entry of a stream cannot be changed: add another and delete this one.',
  bytesLong: (count: string): string => `${count} bytes`,
  hint: 'Enter to save · Shift+Enter new line · Esc to cancel',
  editDialog: (name: string): string => `Edit the value of ${name}`,
  save: 'Save',
  cancel: 'Cancel',
  groupsReadOnly: 'Groups are read-only in this release: use the console to create, acknowledge or claim.',
  noGroups: 'No consumer groups.',
  nothingPending: 'Nothing pending.',
};
