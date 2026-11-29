/**
 * The result of a run once it has ended (`playground.run`, `playground.results`): from the last message of its process,
 * or from the process ending before the script did, with the lines it printed and the notes of the sessions closed
 * for it (`playground.sessions`). And the lines the Log writes under the source **Playground**.
 */

/**
 * The line of an error thrown while the script ran, in the script: the line of the rewritten text the error reports
 * (which is the line of the text run), moved to where that text starts in the script.
 */
export function scriptLine(lineInText: number | undefined, firstLine: number): number | undefined {
  return lineInText === undefined ? undefined : firstLine + lineInText - 1;
}

/**
 * The message of an error thrown by the script: its name first when it is not a plain `Error`, *TypeError: u is
 * null*, unless the message already starts with it.
 */
export function errorMessage(name: string, message: string): string {
  return name !== '' && name !== 'Error' && !message.startsWith(name) ? `${name}: ${message}` : message;
}
