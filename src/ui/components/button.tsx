/**
 * The button of the kit (D88, D90): 28 px high, a radius of 6 px, in four weights. **primary** is filled in the accent,
 * one per view (D65); **secondary** is outlined; **plain** has no border until hovered, for toolbars; **danger** is
 * outlined in the error color, for an action that removes or changes much. Each is hovered, pressed, focused (the ring
 * of `:focus-visible`) and disabled. A button that stays down (`aria-pressed`) is drawn on the selected color.
 */
import type { ButtonHTMLAttributes, ReactNode, Ref } from 'react';
import styles from './button.module.css';

/** How much a button weighs in its view. */
export type ButtonWeight = 'primary' | 'secondary' | 'plain' | 'danger';

/** How large a button is: the kit's 28 px, or 22 px in a dense row (a line of a list, a cell). */
export type ButtonSize = 'normal' | 'small';

/** What a button is given: what a `<button>` takes, its weight, its size and an icon before its text. */
export interface ButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  readonly weight?: ButtonWeight;
  readonly size?: ButtonSize;
  /** A codicon's name (`refresh`), drawn before the text. */
  readonly icon?: string;
  readonly ref?: Ref<HTMLButtonElement>;
  readonly children?: ReactNode;
}

/** The classes of a button of this weight and size, for an element that must look like one (a link, a trigger). */
export function buttonClass(weight: ButtonWeight = 'secondary', size: ButtonSize = 'normal', more?: string): string {
  return [styles['button'], styles[weight], size === 'small' ? styles['small'] : undefined, more]
    .filter((name) => name !== undefined && name !== '')
    .join(' ');
}

/** A button of the kit. */
export function Button({
  weight = 'secondary',
  size = 'normal',
  icon,
  className,
  type = 'button',
  children,
  ...rest
}: ButtonProps): React.JSX.Element {
  return (
    <button {...rest} type={type} className={buttonClass(weight, size, className)}>
      {icon === undefined ? null : (
        <span className={`codicon codicon-${icon} ${styles['icon'] ?? ''}`} aria-hidden="true" />
      )}
      {children}
    </button>
  );
}
