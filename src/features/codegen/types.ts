/**
 * Feature: codegen.types
 *
 * How each BSON type is written in each language: an ObjectId stays an ObjectId, a date a date, a Long a Long. The
 * writers of the values are those of the languages' own cards; this module chooses among them, says what each value
 * needs (the BSON classes of Node.js, the import lines of Python, the imports of Java, the imports and functions of
 * Go), and writes the code of a query in the language chosen.
 */
import { csharpCode } from './csharp';
import { goCode } from './go';
import { javaCode } from './java';
import { mongoshCode } from './mongosh';
import { nodejsCode } from './nodejs';
import { pythonCode } from './python';
import type { CodeQuery, CodeTarget } from './source';

/** The languages, in the order of the tabs of the Code section. */
export type CodeLanguage = 'mongosh' | 'nodejs' | 'python' | 'java' | 'csharp' | 'go';

/** The languages with their names, in the order of the tabs. */
export const codeLanguages: readonly { readonly language: CodeLanguage; readonly label: string }[] = [
  { language: 'mongosh', label: 'mongosh' },
  { language: 'nodejs', label: 'Node.js' },
  { language: 'python', label: 'Python' },
  { language: 'java', label: 'Java' },
  { language: 'csharp', label: 'C#' },
  { language: 'go', label: 'Go' },
];

/** The code of a query in a language: the lines, or the whole program. */
export function generatedCode(language: CodeLanguage, query: CodeQuery, target: CodeTarget): string {
  switch (language) {
    case 'mongosh':
      return mongoshCode(query, target);
    case 'nodejs':
      return nodejsCode(query, target);
    case 'python':
      return pythonCode(query, target);
    case 'java':
      return javaCode(query, target);
    case 'csharp':
      return csharpCode(query, target);
    case 'go':
      return goCode(query, target);
  }
}
