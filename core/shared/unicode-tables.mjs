// Writes `src/js/unicode.rs`: the tables of Unicode that the ports of `palette.rank` and `saved-query.file-path` need to
// fold text exactly as JavaScript's `normalize('NFD')`, `normalize('NFKD')`, `\p{M}` and `\p{Nd}` do, taken from the
// JavaScript engine that runs this script, so that the Rust gives the same text as the TypeScript.
//
//     node core/shared/unicode-tables.mjs > core/shared/src/js/unicode.rs && cargo fmt --all
import process from 'node:process';

const mark = /^\p{M}$/u;
const digit = /^\p{Nd}$/u;
const hangulFirst = 0xac00;
const hangulLast = 0xd7a3;

/**
 * @param {(character: string) => boolean} test
 * @returns {[number, number][]}
 */
function ranges(test) {
  /** @type {[number, number][]} */
  const found = [];
  /** @type {number | undefined} */
  let start;
  for (let point = 0; point <= 0x110000; point += 1) {
    const inside = point < 0x110000 && !(point >= 0xd800 && point <= 0xdfff) && test(String.fromCodePoint(point));
    if (inside && start === undefined) {
      start = point;
    } else if (!inside && start !== undefined) {
      found.push([start, point - 1]);
      start = undefined;
    }
  }
  return found;
}

/** @param {number} point */
function hex(point) {
  return `0x${point.toString(16).padStart(4, '0')}`;
}

/** @param {string} text */
function rustText(text) {
  return JSON.stringify(text).replace(/\\u([0-9a-f]{4})/gu, (_, code) => `\\u{${code}}`);
}

const marks = ranges((character) => mark.test(character));
const digits = ranges((character) => digit.test(character));
const folds = [];
const slugs = [];
for (let point = 0; point < 0x110000; point += 1) {
  if (point >= 0xd800 && point <= 0xdfff) {
    continue;
  }
  const character = String.fromCodePoint(point);
  if (!mark.test(character) && !(point >= hangulFirst && point <= hangulLast)) {
    const folded = character.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase();
    if (folded !== character.toLowerCase()) {
      folds.push([point, folded]);
    }
  }
  if (point > 0x7f) {
    const slug = character
      .normalize('NFKD')
      .replace(/[\u{0300}-\u{036F}]/gu, '')
      .toLowerCase()
      .replace(/[^a-z0-9]/gu, '-');
    if (/[a-z0-9]/u.test(slug)) {
      slugs.push([point, slug]);
    }
  }
}

const lines = [
  '//! Tables of Unicode, written by `core/shared/unicode-tables.mjs` from the JavaScript engine that ran it (Unicode',
  `//! ${process.versions.unicode}), so that text is folded exactly as the TypeScript folded it: the combining marks (\`\\p{M}\`), the`,
  "//! decimal digits (`\\p{Nd}`), a character without its accents (`normalize('NFD')` without `\\p{M}`, in lower case)",
  "//! and the letters and digits a character gives a file name (`normalize('NFKD')`). Not written by hand.",
  '',
  '/// The combining marks, `\\p{M}`: ranges of code points, in order.',
  'pub(crate) const MARKS: &[(u32, u32)] = &[',
  ...marks.map(([from, to]) => `    (${hex(from)}, ${hex(to)}),`),
  '];',
  '',
  '/// The decimal digits, `\\p{Nd}`: ranges of code points, in order.',
  'pub(crate) const DIGITS: &[(u32, u32)] = &[',
  ...digits.map(([from, to]) => `    (${hex(from)}, ${hex(to)}),`),
  '];',
  '',
  "/// The characters (but the marks and the Hangul syllables) that `normalize('NFD')` without `\\p{M}`, in lower",
  '/// case, writes otherwise than `toLowerCase` alone, and what it writes; by code point, in order.',
  'pub(crate) const FOLDS: &[(u32, &str)] = &[',
  ...folds.map(([point, text]) => `    (${hex(point)}, ${rustText(text)}),`),
  '];',
  '',
  "/// The characters above ASCII that give a file name a letter or a digit: `normalize('NFKD')` without U+0300 to",
  '/// U+036F, in lower case, each character other than `a` to `z` and `0` to `9` written `-`; by code point, in order.',
  'pub(crate) const SLUGS: &[(u32, &str)] = &[',
  ...slugs.map(([point, text]) => `    (${hex(point)}, ${rustText(text)}),`),
  '];',
  '',
];
process.stdout.write(lines.join('\n'));
