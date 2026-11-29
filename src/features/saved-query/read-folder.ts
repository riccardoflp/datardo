/**
 * Feature: saved-query.read-folder
 *
 * A file of a connection's queries folder that could not be read, as the core says it
 * (`core/features/src/saved_query/read_folder.rs`), which reads every saved query of the folder and reports each file
 * it could not read once.
 */

/** A file that could not be read, with its path inside the queries folder and why. */
export interface SkippedFile {
  readonly file: string;
  readonly message: string;
}
