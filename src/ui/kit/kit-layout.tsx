/** The parts of the page of the kit: a section with its heading, and a row of controls. */
import type { ReactNode } from 'react';
import styles from './kit-page.module.css';

/** A section of the page, with its heading. */
export function KitSection({
  title,
  wide,
  children,
}: {
  readonly title: string;
  readonly wide?: boolean;
  readonly children: ReactNode;
}): React.JSX.Element {
  return (
    <section className={wide === true ? styles['wide'] : styles['section']} aria-label={title}>
      <h2 className={styles['heading']}>{title}</h2>
      {children}
    </section>
  );
}

/** A row of controls. */
export function KitRow({ children }: { readonly children: ReactNode }): React.JSX.Element {
  return <div className={styles['row']}>{children}</div>;
}
