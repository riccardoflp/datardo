/**
 * Feature: tree.count
 *
 * Reads the number of documents of the collections of an expanded database, the estimate the server keeps
 * (`estimatedDocumentCount`, which scans nothing), and writes counts and sizes in short beside the nodes. Each count
 * is a request of its own: one that fails leaves its collection without a count, and shows no error.
 */

/** A whole number with a comma every three digits: `1,204`. */
export function withSeparators(count: number): string {
  return String(Math.round(count)).replace(/\B(?=(\d{3})+(?!\d))/gu, ',');
}

const shortUnits = [
  { size: 1e3, letter: 'K' },
  { size: 1e6, letter: 'M' },
  { size: 1e9, letter: 'B' },
] as const;

/** A figure of a unit: one decimal under 100, none from 100, and no `.0`. */
function figure(value: number): { readonly text: string; readonly rounded: number } {
  if (value < 100) {
    const tenths = Math.round(value * 10) / 10;
    if (tenths < 100) {
      return { text: String(tenths), rounded: tenths };
    }
  }
  const whole = Math.round(value);
  return { text: String(whole), rounded: whole };
}

/**
 * A count in short: with separators under 10,000 (`980`, `1,204`); in thousands, millions or billions from there,
 * with one decimal while the figure is under 100 and no `.0` (`12.3K`, `120K`, `1.3M`, `2B`). Datardo's choice.
 */
export function countText(count: number): string {
  if (count < 10_000) {
    return withSeparators(count);
  }
  let index = shortUnits.findLastIndex((unit) => count >= unit.size);
  for (;;) {
    const unit = shortUnits[index] ?? shortUnits[0];
    const { text, rounded } = figure(count / unit.size);
    const next = shortUnits[index + 1];
    if (rounded < 1000 || next === undefined) {
      return `${text}${unit.letter}`;
    }
    index += 1;
  }
}

const sizeUnits = ['B', 'KB', 'MB', 'GB', 'TB'] as const;

/** A size in bytes, by 1,024, with one decimal except for `B` (`512 B`, `1.5 KB`, `1.0 GB`); a size of 0 is not written. */
export function sizeText(bytes: number): string {
  if (bytes <= 0 || !Number.isFinite(bytes)) {
    return '';
  }
  const index = Math.min(sizeUnits.length - 1, Math.floor(Math.log(bytes) / Math.log(1024)));
  const unit = sizeUnits[index] ?? 'B';
  return `${(bytes / 1024 ** index).toFixed(index === 0 ? 0 : 1)} ${unit}`;
}

/** The counts of a database's collections once they arrived, beside the counts of the other databases. */
export function withCounts(
  counts: Readonly<Record<string, number>>,
  database: string,
  arrived: Readonly<Record<string, number>>,
): Readonly<Record<string, number>> {
  const others = Object.entries(counts).filter(([name]) => !name.startsWith(`${database}.`));
  const ours = Object.entries(arrived).map(([collection, count]) => [`${database}.${collection}`, count] as const);
  return Object.fromEntries([...others, ...ours]);
}
