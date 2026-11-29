/**
 * The system's dialogs of a file or a folder that an export, an import, a backup and a restore ask with: what a dialog
 * is, and the arguments of the app read the main process answers with the path chosen, or `null` when the dialog was
 * closed (`transfer.choose-path`, `backup.choose-path`). Each dialog starts in the folder last chosen in its area.
 */
import type { Json } from '../../../shared/engine-request';

/** What a dialog is: save, open or folder, its title and button, the name it proposes, its filters. */
export interface PathDialog {
  readonly mode: 'save' | 'open' | 'folder';
  readonly title: string;
  readonly button: string;
  /** The name a save dialog proposes. */
  readonly name?: string;
  readonly filters?: readonly { readonly name: string; readonly extensions: readonly string[] }[];
}

/** A dialog as the arguments of its read. */
export function dialogArgs(dialog: PathDialog): Json {
  return {
    mode: dialog.mode,
    title: dialog.title,
    button: dialog.button,
    ...(dialog.name === undefined ? {} : { name: dialog.name }),
    ...(dialog.filters === undefined
      ? {}
      : { filters: dialog.filters.map((filter) => ({ name: filter.name, extensions: [...filter.extensions] })) }),
  };
}
