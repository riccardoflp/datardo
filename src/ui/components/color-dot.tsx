/**
 * The dot of a color in the kit (D90): a round mark of 10 px, filled with a preset of the connection colors
 * (`data-color`, base.css) or with a color given as `--connection-color`, or ringed when there is none. A select of
 * colors draws it before each entry.
 */
import type { CSSProperties } from 'react';
import styles from './color-dot.module.css';

/** What a dot is given: the name of a preset, or a color of the user's (`#4fd1b5`). */
export interface ColorDotProps {
  readonly preset?: string | undefined;
  readonly custom?: string | undefined;
  readonly className?: string | undefined;
}

/** A dot of a color. */
export function ColorDot({ preset, custom, className }: ColorDotProps): React.JSX.Element {
  const style = custom === undefined ? undefined : ({ '--connection-color': custom } as CSSProperties);
  return (
    <span
      className={[styles['dot'], className].filter(Boolean).join(' ')}
      data-color={custom === undefined ? preset : 'custom'}
      style={style}
      aria-hidden="true"
    />
  );
}
