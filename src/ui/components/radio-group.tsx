/**
 * The radio group of the kit (D90): round radios of 16 px with a border of 1.5 px at 3:1, the chosen one ringed in the
 * accent with a dot. They are the page's own `<input type="radio">` with the browser's look taken away and drawn from
 * the tokens, in a `radiogroup` that has a name, so that the arrows move between them as in any radio group.
 */
import { useId, type ReactNode } from 'react';
import styles from './radio-group.module.css';

/** One choice of a radio group. */
export interface RadioChoice<Value extends string> {
  readonly value: Value;
  readonly label: ReactNode;
  readonly disabled?: boolean;
  /** The identifier of the choice's element, written whole by the caller (`data-feature`). */
  readonly element?: string;
  /** Attributes the tests or the page find the radio by (`data-field`). */
  readonly data?: Readonly<Record<`data-${string}`, string>>;
}

/** What a radio group is given. */
export interface RadioGroupProps<Value extends string> {
  /** The group's accessible name; `labelledBy` when a heading names it. */
  readonly label?: string;
  readonly labelledBy?: string;
  readonly value: Value | undefined;
  readonly choices: readonly RadioChoice<Value>[];
  readonly onChange: (value: Value) => void;
  readonly disabled?: boolean;
  /** Side by side, or one under the other. */
  readonly direction?: 'row' | 'column';
  readonly className?: string | undefined;
  /** The identifier of the group's element (`data-feature`). */
  readonly element?: string;
}

/** A radio group. */
export function RadioGroup<Value extends string>(props: RadioGroupProps<Value>): React.JSX.Element {
  const name = useId();
  const classes = [styles['group'], props.direction === 'column' ? styles['column'] : undefined, props.className];
  return (
    <div
      role="radiogroup"
      className={classes.filter(Boolean).join(' ')}
      aria-label={props.label}
      aria-labelledby={props.labelledBy}
      aria-disabled={props.disabled === true ? true : undefined}
      data-feature={props.element}
    >
      {props.choices.map((choice) => {
        const disabled = props.disabled === true || choice.disabled === true;
        return (
          <label key={choice.value} className={styles['choice']} data-disabled={disabled ? 'true' : undefined}>
            <input
              {...choice.data}
              type="radio"
              className={styles['radio']}
              name={name}
              value={choice.value}
              checked={props.value === choice.value}
              disabled={disabled}
              data-feature={choice.element}
              onChange={() => {
                props.onChange(choice.value);
              }}
            />
            <span>{choice.label}</span>
          </label>
        );
      })}
    </div>
  );
}
