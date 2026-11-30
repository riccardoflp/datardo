/**
 * The icon button of the kit (D90): 28 × 28 px, a codicon in the middle, its name as its accessible name and as its
 * tooltip, with the key that does the same. It is secondary (outlined) or plain (no border until hovered).
 */
import type { ButtonHTMLAttributes, Ref } from 'react';
import { buttonClass, type ButtonSize } from './button';
import styles from './icon-button.module.css';
import { Tooltip, type TooltipSide } from './tooltip';

/** What an icon button is given: what a `<button>` takes, its icon, its name and the key that does the same. */
export interface IconButtonProps extends Omit<ButtonHTMLAttributes<HTMLButtonElement>, 'children'> {
  /** A codicon's name (`copy`). */
  readonly icon: string;
  /** Its accessible name, shown as its tooltip. */
  readonly label: string;
  /** The tooltip when it says more than the name. */
  readonly tooltip?: string;
  readonly shortcut?: string;
  readonly weight?: 'secondary' | 'plain';
  readonly size?: ButtonSize;
  readonly side?: TooltipSide;
  readonly ref?: Ref<HTMLButtonElement>;
}

/** An icon button, with its tooltip. */
export function IconButton({
  icon,
  label,
  tooltip,
  shortcut,
  weight = 'plain',
  size = 'normal',
  side,
  className,
  type = 'button',
  ...rest
}: IconButtonProps): React.JSX.Element {
  const square = size === 'small' ? styles['small'] : styles['square'];
  return (
    <Tooltip
      content={tooltip ?? label}
      {...(shortcut === undefined ? {} : { shortcut })}
      {...(side === undefined ? {} : { side })}
    >
      <button
        {...rest}
        type={type}
        aria-label={label}
        className={buttonClass(weight, size, [square, className].filter(Boolean).join(' '))}
      >
        <span className={`codicon codicon-${icon} ${styles['icon'] ?? ''}`} aria-hidden="true" />
      </button>
    </Tooltip>
  );
}
