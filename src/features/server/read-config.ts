/**
 * Feature: server.read-config
 *
 * The parameters of the server and their values (`CONFIG GET *`), sorted by name, as the core sends them: it masks
 * the secrets as soon as the reply is read (`core/features/src/server/read_config.rs`), so that the value of a
 * password never reaches the window, the Log, the clipboard or an AI assistant. An empty secret stays empty, so that
 * the page can say that no password is set.
 */

/** A parameter of the server and its value as text; a secret that is set is `***`. */
export interface ConfigParameter {
  readonly name: string;
  readonly value: string;
  readonly secret: boolean;
}
