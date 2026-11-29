/**
 * The badge of the kit (D90): a round label 20 px high for a count or a state, in the neutral, accent, warning or error
 * color on a soft ground, or outlined for a state that waits (**not applied**).
 */
import type { HTMLAttributes, ReactNode } from 'react';
import styles from './badge.module.css';

/** The color of a badge. */
export type BadgeTone = 'neutral' | 'accent' | 'warning' | 'danger' | 'outline';

/** What a badge is given: what a `<span>` takes, and its tone. */
export interface BadgeProps extends HTMLAttributes<HTMLSpanElement> {
  readonly tone?: BadgeTone;
  readonly children?: ReactNode;
}

/** A badge. */
export function Badge({ tone = 'neutral', className, children, ...rest }: BadgeProps): React.JSX.Element {
  return (
    <span {...rest} className={[styles['badge'], styles[tone], className].filter(Boolean).join(' ')}>
      {children}
    </span>
  );
}
