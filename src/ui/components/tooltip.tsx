/**
 * The tooltip of the kit (D90): light on the dark theme and dark on the light one, with the key that does the same in
 * mono after the text. It is Radix's tooltip (D3), shown on hover and on focus after a short wait, and it carries its
 * own provider so that it works in a dialog or a page drawn outside the islands.
 */
import * as RadixTooltip from '@radix-ui/react-tooltip';
import type { ReactElement, ReactNode } from 'react';
import styles from './tooltip.module.css';

/** Where a tooltip shows, from its trigger. */
export type TooltipSide = 'top' | 'right' | 'bottom' | 'left';

/** What a tooltip is given: its text, the key that does the same, and the one element it is about. */
export interface TooltipProps {
  readonly content: ReactNode;
  /** The keys, as the window writes them (`Ctrl+E`). */
  readonly shortcut?: string;
  readonly side?: TooltipSide;
  /** Shown at once and kept, for the page of the kit. */
  readonly open?: boolean;
  /** One element that takes a ref (a button). */
  readonly children: ReactElement;
}

/** How long the pointer rests on a control before its tooltip shows. */
const delayMs = 400;

/** What a tooltip says: its text, then its key. */
function TooltipBody({
  content,
  shortcut,
}: {
  readonly content: ReactNode;
  readonly shortcut?: string;
}): React.JSX.Element {
  return (
    <>
      {content}
      {shortcut === undefined ? null : <kbd className={styles['key']}>{shortcut}</kbd>}
    </>
  );
}

/** A tooltip drawn where it is, shown at rest, for the page of the kit. */
export function StillTooltip(props: { readonly content: ReactNode; readonly shortcut?: string }): React.JSX.Element {
  return (
    <span className={`${styles['tooltip'] ?? ''} ${styles['still'] ?? ''}`}>
      <TooltipBody {...props} />
    </span>
  );
}

/** A control with its tooltip. */
export function Tooltip({ content, shortcut, side = 'bottom', open, children }: TooltipProps): React.JSX.Element {
  return (
    <RadixTooltip.Provider delayDuration={delayMs} disableHoverableContent>
      <RadixTooltip.Root {...(open === undefined ? {} : { open })}>
        <RadixTooltip.Trigger asChild>{children}</RadixTooltip.Trigger>
        <RadixTooltip.Portal>
          <RadixTooltip.Content className={styles['tooltip']} side={side} sideOffset={6} collisionPadding={8}>
            <TooltipBody content={content} {...(shortcut === undefined ? {} : { shortcut })} />
          </RadixTooltip.Content>
        </RadixTooltip.Portal>
      </RadixTooltip.Root>
    </RadixTooltip.Provider>
  );
}
