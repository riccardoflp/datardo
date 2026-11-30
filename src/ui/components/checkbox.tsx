/**
 * The checkbox of the kit (D90): a box of 16 px with a radius of 4 px and a border of 1.5 px at 3:1 against its ground
 * (R10.10), filled in the accent with a tick when on and a dash when mixed (part of a set is on). It is the page's own
 * `<input type="checkbox">` with the browser's look taken away (`appearance: none`) and drawn from the tokens, so that
 * it keeps what a checkbox does for the keyboard, a label and the tests, and looks the same in WebKit and Chromium.
 */
import { useEffect, useRef, type InputHTMLAttributes, type ReactNode, type Ref } from 'react';
import { DashMark, TickMark } from './marks';
import styles from './checkbox.module.css';

/** Whether a checkbox is on, off, or on for a part of what it stands for. */
export type CheckState = boolean | 'mixed';

/** What a checkbox is given: what an `<input>` takes but its type, its state, and its label after it. */
export interface CheckboxProps extends Omit<InputHTMLAttributes<HTMLInputElement>, 'type' | 'checked' | 'onChange'> {
  readonly checked: CheckState;
  /** The new state: a mixed box turns on. */
  readonly onChange?: (checked: boolean) => void;
  /** The text after the box, which labels it; absent, the box is labeled by `aria-label` or a label around it. */
  readonly label?: ReactNode;
  readonly ref?: Ref<HTMLInputElement>;
}

/** The box alone, for a place that has its own label. */
function Box({ checked, onChange, className, ref, ...rest }: Omit<CheckboxProps, 'label'>): React.JSX.Element {
  const own = useRef<HTMLInputElement | null>(null);
  useEffect(() => {
    if (own.current !== null) {
      own.current.indeterminate = checked === 'mixed';
    }
  }, [checked]);
  return (
    <span className={[styles['box'], className].filter(Boolean).join(' ')}>
      <input
        {...rest}
        ref={(element) => {
          own.current = element;
          if (typeof ref === 'function') {
            ref(element);
          } else if (ref !== null && ref !== undefined) {
            ref.current = element;
          }
        }}
        type="checkbox"
        className={styles['input']}
        checked={checked === true}
        data-mixed={checked === 'mixed' ? 'true' : undefined}
        onChange={(event) => {
          onChange?.(event.target.checked);
        }}
      />
      {checked === 'mixed' ? <DashMark className={styles['mark']} /> : <TickMark className={styles['mark']} />}
    </span>
  );
}

/** A checkbox, with its label after it when it has one. */
export function Checkbox({ label, ...props }: CheckboxProps): React.JSX.Element {
  if (label === undefined) {
    return <Box {...props} />;
  }
  return (
    <label className={styles['label']} data-disabled={props.disabled === true ? 'true' : undefined}>
      <Box {...props} />
      <span className={styles['text']}>{label}</span>
    </label>
  );
}
