/**
 * The segmented control of the kit (D90): the choices side by side on a dark well, the chosen one raised. Each choice
 * is a button that stays down (`aria-pressed`) in a `group` that has a name: one of a few views or modes, chosen with
 * a click, `Tab` and `Space`; `Left` and `Right` move the focus between the choices. A choice may start a feature of
 * its own (`element`).
 */
import type { ReactNode } from 'react';
import styles from './segmented.module.css';

/** One choice of a segmented control. */
export interface SegmentedChoice<Value extends string> {
  readonly value: Value;
  readonly label: ReactNode;
  /** Its accessible name when its label is an icon, and its tooltip. */
  readonly name?: string;
  /** Its tooltip, when its label is its name. */
  readonly tip?: string;
  readonly disabled?: boolean;
  /** The identifier of the choice's element, written whole by the caller (`data-feature`). */
  readonly element?: string;
}

/** What a segmented control is given. */
export interface SegmentedProps<Value extends string> {
  /** The group's accessible name. */
  readonly label: string;
  readonly value: Value | undefined;
  readonly choices: readonly SegmentedChoice<Value>[];
  readonly onChange: (value: Value) => void;
  readonly disabled?: boolean;
  readonly className?: string | undefined;
}

/** `Left` and `Right` move the focus to the choice before or after, past the disabled ones. */
function moveFocus(event: React.KeyboardEvent<HTMLDivElement>): void {
  const step = event.key === 'ArrowRight' ? 1 : event.key === 'ArrowLeft' ? -1 : 0;
  if (step === 0) {
    return;
  }
  const choices = [...event.currentTarget.querySelectorAll<HTMLButtonElement>('button:not(:disabled)')];
  const at = choices.findIndex((choice) => choice === document.activeElement);
  const next = choices[at + step];
  if (at >= 0 && next !== undefined) {
    event.preventDefault();
    next.focus();
  }
}

/** A segmented control. */
export function Segmented<Value extends string>(props: SegmentedProps<Value>): React.JSX.Element {
  return (
    <div
      role="group"
      aria-label={props.label}
      className={[styles['well'], props.className].filter(Boolean).join(' ')}
      onKeyDown={moveFocus}
    >
      {props.choices.map((choice) => (
        <button
          key={choice.value}
          type="button"
          className={styles['choice']}
          aria-pressed={props.value === choice.value}
          aria-label={choice.name}
          title={choice.tip ?? choice.name}
          disabled={props.disabled === true || choice.disabled === true}
          data-feature={choice.element}
          onClick={() => {
            props.onChange(choice.value);
          }}
        >
          {choice.label}
        </button>
      ))}
    </div>
  );
}
