// Writes the JSON fixture of the Rust tests of the regular expressions of `table.match`:
// node scripts/run-ts.mjs "$PWD" scripts/fixtures/table-match.ts core/features/tests/fixtures/table
// npx prettier --write core/features/tests/fixtures/table
/**
 * What `regexOf` gives for patterns with every option JavaScript has (`i`, `m`, `s`), `x`, the flag `u` it tries first
 * and the patterns that only compile without it, and the patterns JavaScript cannot read: whether each matches a text,
 * or the message of its refusal, so that the Rust engine gives the same answers.
 */
import { mkdirSync, writeFileSync } from 'node:fs';
import { regexMatches, regexOf } from '../../src/features/table/matching/regex';

const out = process.argv[process.argv.length - 1] ?? '.';

const cases: readonly (readonly [string, string, readonly string[]])[] = [
  ['^a', '', ['Ada', 'ada']],
  ['^a', 'i', ['Ada', 'bda']],
  ['^b$', '', ['a\nb\nc', 'b']],
  ['^b$', 'm', ['a\nb\nc', 'a\r\nb']],
  ['a.b', '', ['a\nb', 'a b', 'a b']],
  ['a.b', 's', ['a\nb', 'a b']],
  ['a.b', 'ims', ['A\nB']],
  ['a d a # the name', 'ix', ['Ada', 'a d a']],
  ['a\\ b[ ]c', 'x', ['a b c', 'abc']],
  ['[#]x', 'x', ['#x']],
  ['^.$', '', ['😀', 'é', 'é']],
  ['^\\q.$', '', ['q😀', 'qa']],
  ['^\\q..$', '', ['q😀']],
  ['\\u{1F600}', '', ['😀', 'u'.repeat(1)]],
  ['[😀]', '', ['😀', 'x']],
  ['\\p{L}+', '', ['àbc', '123']],
  ['^\\w+$', 'i', ['ſ', 'K', 'k']],
  ['straße', 'i', ['STRASSE', 'Straße']],
  ['^[a-z]+$', 'i', ['ABC', 'aBc']],
  ['(?<year>\\d{4})-\\k<year>', '', ['2024-2024', '2024-2025']],
  ['(?<=\\$)\\d+', '', ['cost $42', 'cost 42']],
  ['\\bfoo\\b', '', ['a foo b', 'afoob']],
  ['^\\d{3}$', '', ['١٢٣', '123']],
  ['a{2,}', '', ['aa', 'a']],
  ['\\cJ', '', ['\n']],
  ['\\x41', '', ['A']],
  ['\\0', '', ['\0']],
  [']', '', [']']],
  ['{', '', ['{']],
  ['a{', '', ['a{']],
  ['(', '', ['(']],
  ['a{2,1}', 'i', ['aa']],
  ['[b-a]', '', ['a']],
  ['(?<n>a)(?<n>b)', '', ['ab']],
  ['\\', '', ['\\']],
  ['*', '', ['*']],
  ['(?', 'x', ['?']],
  ['[', '', ['[']],
  ['a)', 'm', ['a)']],
  ['x*+', '', ['x']],
];

const results = cases.map(([pattern, options, texts]) => {
  try {
    const expression = regexOf(pattern, options);
    return { pattern, options, matches: texts.map((text) => [text, regexMatches(expression, text)]) };
  } catch (error: unknown) {
    return { pattern, options, refused: error instanceof Error ? error.message : String(error) };
  }
});

mkdirSync(out, { recursive: true });
writeFileSync(`${out}/regex.json`, `${JSON.stringify(results, null, 2)}\n`);
