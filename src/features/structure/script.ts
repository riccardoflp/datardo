/**
 * Feature: structure.script
 *
 * The mongosh script that makes the right database like the left one: the steps of every difference, in an order
 * that runs, the steps that drop something commented out unless asked, and what no command can do said in comments.
 * It writes nothing to a database. The core writes it too (`core/features/src/structure/script.rs`); the window keeps
 * the lines of a difference's steps for the page. Ported from Mongoster's `src/shared/structure.ts › structureScript`,
 * `stepLines`.
 */
import { text } from './text';
import type { StructureDifference, StructureStep } from './types';
import { commandText } from './model/commands';

/** The lines of some steps: the note of each, then its command, behind `// ` when it drops something without drops. */
export function stepLines(steps: readonly StructureStep[], database: string, drops: boolean): readonly string[] {
  const lines: string[] = [];
  for (const step of steps) {
    if (step.note !== undefined) {
      lines.push(`// ${step.note}`);
    }
    if (step.operation === undefined) {
      continue;
    }
    const command = `${commandText(step.operation, database)};`.split('\n');
    if (step.destructive && !drops) {
      lines.push(text.script.optional, ...command.map((line) => `// ${line}`));
    } else {
      lines.push(...(step.destructive ? [text.script.destructive] : []), ...command);
    }
  }
  return lines;
}

/**
 * The steps of one difference alone, as **Copy script** of the inspector island copies them and *Steps on the right*
 * shows them: without the header, `use(…)` or the head line, ending with a new line.
 */
export function differenceScript(difference: StructureDifference, database: string, drops: boolean): string {
  return `${stepLines(difference.steps, database, drops).join('\n')}\n`;
}
