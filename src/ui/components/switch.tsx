/**
 * The switch of the kit (D90): 30 × 18 px, its knob at the left on a dark track when off, at the right on the accent
 * when on. It is an `<input type="checkbox">` with the role `switch`, its look taken away and drawn from the tokens, so
 * that `Space` turns it and a label around it names it. A switch acts at once; a choice saved later is a checkbox.
 */
import type { InputHTMLAttributes, ReactNode, Ref } from 'react';
import styles from './switch.module.css';

/** What a switch is given: what an `<input>` takes but its type, its state, and its label after it. */
export interface SwitchProps extends Omit<InputHTMLAttributes<HTMLInputElement>, 'type' | 'checked' | 'onChange'> {
  readonly checked: boolean;
  readonly onChange?: (checked: boolean) => void;
  readonly label?: ReactNode;
  readonly ref?: Ref<HTMLInputElement>;
}

/** The switch alone. */
function Track({ checked, onChange, className, ...rest }: Omit<SwitchProps, 'label'>): React.JSX.Element {
  return (
    <input
      {...rest}
      type="checkbox"
      role="switch"
      className={[styles['switch'], className].filter(Boolean).join(' ')}
      checked={checked}
      onChange={(event) => {
        onChange?.(event.target.checked);
      }}
    />
  );
}

/** A switch, with its label after it when it has one. */
export function Switch({ label, ...props }: SwitchProps): React.JSX.Element {
  if (label === undefined) {
    return <Track {...props} />;
  }
  return (
    <label className={styles['label']} data-disabled={props.disabled === true ? 'true' : undefined}>
      <Track {...props} />
      <span>{label}</span>
    </label>
  );
}
