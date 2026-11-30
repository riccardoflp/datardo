/**
 * What a key does to the select of the kit, as the select-only combobox of the WAI-ARIA Authoring Practices says: closed,
 * the arrows, `Enter`, `Space`, `Home`, `End` and a letter open its list; open, the arrows, `Home`, `End`, `Page Up`
 * and `Page Down` move to an entry, `Enter`, `Space`, `Tab` and `Alt+Up` choose the one in view and close the list, and
 * typing finds the next entry whose name starts with what was typed in the last half second. Disabled entries are
 * skipped. Pure: the component keeps the state and does what the step says.
 */

/** What a select needs to know of its entries. */
export interface SelectEntry {
  readonly label: string;
  readonly disabled: boolean;
}

/** Where the select is when a key is pressed. */
export interface SelectKeyInput {
  readonly key: string;
  readonly altKey: boolean;
  readonly open: boolean;
  /** The entry in view in the open list. */
  readonly active: number;
  /** The entry chosen, -1 when none is. */
  readonly chosen: number;
  readonly entries: readonly SelectEntry[];
  /** What was typed in the last half second. */
  readonly typed: string;
}

/** What the key does. */
export type SelectStep =
  | { readonly kind: 'none' }
  | { readonly kind: 'open'; readonly active: number }
  | { readonly kind: 'move'; readonly active: number }
  | { readonly kind: 'choose'; readonly index: number }
  | { readonly kind: 'close' };

/** A step, what is typed now, and whether the key's own action is kept from happening (`Tab` keeps moving on). */
export interface SelectKeyResult {
  readonly step: SelectStep;
  readonly typed: string;
  readonly handled: boolean;
}

/** How long the letters typed are kept together to find an entry. */
export const typeaheadMs = 500;

/** How many entries `Page Up` and `Page Down` move. */
const pageStep = 10;

/** The entry an arrow or a page key goes to: the next one that is not disabled that way, else where it was. */
export function stepTo(entries: readonly SelectEntry[], from: number, step: number): number {
  const direction = Math.sign(step);
  let found = from;
  let moved = 0;
  for (let at = from + direction; at >= 0 && at < entries.length && moved < Math.abs(step); at += direction) {
    if (entries[at]?.disabled !== true) {
      found = at;
      moved += 1;
    }
  }
  return found;
}

/** The first entry that is not disabled, from the start or from the end; -1 when there is none. */
export function edgeOf(entries: readonly SelectEntry[], end: 'first' | 'last'): number {
  const order = entries.map((_entry, index) => index);
  const indexes = end === 'first' ? order : order.reverse();
  return indexes.find((index) => entries[index]?.disabled !== true) ?? -1;
}

/**
 * The entry that typing finds: the next one after `from` whose name starts with what was typed, from the start again
 * after the last; letters that are all the same go through the entries that start with it, as a native list does.
 */
export function findTyped(entries: readonly SelectEntry[], typed: string, from: number): number {
  const text = typed.toLocaleLowerCase();
  const same = /^(.)\1+$/su.test(text);
  const prefix = same ? String.fromCodePoint(text.codePointAt(0) ?? 0) : text;
  const start = same || /^.$/su.test(text) ? from + 1 : from;
  for (let offset = 0; offset < entries.length; offset += 1) {
    const at = (start + offset + entries.length) % entries.length;
    const entry = entries[at];
    if (entry !== undefined && !entry.disabled && entry.label.toLocaleLowerCase().startsWith(prefix)) {
      return at;
    }
  }
  return -1;
}

/** Whether a key is a letter, a digit or a sign that types (not `Enter`, `ArrowDown` or `F2`). */
function types(key: string): boolean {
  return /^.$/su.test(key);
}

function typing(input: SelectKeyInput): SelectKeyResult {
  const typed = input.typed + input.key;
  const from = input.open ? input.active : input.chosen;
  const found = findTyped(input.entries, typed, from);
  const at = found === -1 ? Math.max(from, edgeOf(input.entries, 'first')) : found;
  return { step: input.open ? { kind: 'move', active: at } : { kind: 'open', active: at }, typed, handled: true };
}

function whenClosed(input: SelectKeyInput): SelectKeyResult {
  const start = input.chosen === -1 ? edgeOf(input.entries, 'first') : input.chosen;
  const open = (active: number): SelectKeyResult => ({ step: { kind: 'open', active }, typed: '', handled: true });
  switch (input.key) {
    case 'ArrowDown':
    case 'ArrowUp':
    case 'Enter':
    case ' ':
      return open(start);
    case 'Home':
      return open(edgeOf(input.entries, 'first'));
    case 'End':
      return open(edgeOf(input.entries, 'last'));
    default:
      return types(input.key) ? typing(input) : { step: { kind: 'none' }, typed: '', handled: false };
  }
}

function whenOpen(input: SelectKeyInput): SelectKeyResult {
  const move = (active: number): SelectKeyResult => ({ step: { kind: 'move', active }, typed: '', handled: true });
  const choose: SelectStep = { kind: 'choose', index: input.active };
  if (input.altKey && input.key === 'ArrowUp') {
    return { step: choose, typed: '', handled: true };
  }
  switch (input.key) {
    case 'ArrowDown':
      return move(stepTo(input.entries, input.active, 1));
    case 'ArrowUp':
      return move(stepTo(input.entries, input.active, -1));
    case 'PageDown':
      return move(stepTo(input.entries, input.active, pageStep));
    case 'PageUp':
      return move(stepTo(input.entries, input.active, -pageStep));
    case 'Home':
      return move(edgeOf(input.entries, 'first'));
    case 'End':
      return move(edgeOf(input.entries, 'last'));
    case 'Enter':
      return { step: choose, typed: '', handled: true };
    case ' ':
      return input.typed === '' ? { step: choose, typed: '', handled: true } : typing(input);
    case 'Tab':
      return { step: choose, typed: '', handled: false };
    case 'Escape':
      return { step: { kind: 'close' }, typed: '', handled: true };
    default:
      return types(input.key) ? typing(input) : { step: { kind: 'none' }, typed: input.typed, handled: false };
  }
}

/** What a key does to a select. */
export function selectKey(input: SelectKeyInput): SelectKeyResult {
  return input.open ? whenOpen(input) : whenClosed(input);
}
