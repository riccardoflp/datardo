/**
 * The open list of the kit's select (D90): a raised box under the select (over it when there is no room below), as wide
 * as the select at least, its entries 28 px high, the chosen one ticked, the one in view on the hovered color. It is
 * drawn in the dialog the select is in, else in the page, so that a dialog takes a click in it as one of its own; it
 * follows the select when the page scrolls or the window changes size. The focus stays on the select, which names
 * the entry in view (`aria-activedescendant`).
 */
import { useLayoutEffect, useRef, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { TickMark } from './marks';
import styles from './select.module.css';

/** One entry of the list. */
export interface SelectListEntry {
  readonly label: string;
  readonly disabled: boolean;
  readonly start?: ReactNode;
  readonly separated?: boolean;
  readonly muted?: boolean;
  readonly value: string;
}

/** What the list is given. */
export interface SelectListProps {
  readonly id: string;
  readonly trigger: HTMLElement;
  readonly entries: readonly SelectListEntry[];
  readonly chosen: number;
  readonly active: number;
  readonly code: boolean;
  /** Its accessible name: the id of the select's label, or the name itself. */
  readonly labelledBy: string | undefined;
  readonly label: string | undefined;
  readonly onHover: (index: number) => void;
  readonly onChoose: (index: number) => void;
}

/** The id of an entry of a list. */
export function entryId(list: string, index: number): string {
  return `${list}-${String(index)}`;
}

/** How far the list is from the select, and from the edges of the window. */
const gapPx = 4;
const edgePx = 8;

/** Puts the list under its select, or over it when there is more room there, and inside the window. */
function place(list: HTMLElement, trigger: HTMLElement): void {
  const box = trigger.getBoundingClientRect();
  list.style.minWidth = `${String(box.width)}px`;
  list.style.left = '0px';
  list.style.top = '0px';
  const origin = list.getBoundingClientRect();
  const below = innerHeight - box.bottom - edgePx - gapPx;
  const above = box.top - edgePx - gapPx;
  const under = list.offsetHeight <= below || below >= above;
  list.style.setProperty('--select-room', `${String(under ? below : above)}px`);
  const top = under ? box.bottom + gapPx : box.top - gapPx - list.offsetHeight;
  const left = Math.max(edgePx, Math.min(box.left, innerWidth - edgePx - list.offsetWidth));
  // The list is placed in the page's pixels, from where it is drawn: a dialog moved by a transform moves it too.
  list.style.left = `${String(left - origin.left)}px`;
  list.style.top = `${String(top - origin.top)}px`;
}

/** Where the list is drawn: in the dialog or the menu its select is in, else in the page. */
function hostOf(trigger: HTMLElement): HTMLElement {
  return trigger.closest<HTMLElement>('[role="dialog"], [role="alertdialog"]') ?? document.body;
}

/** The open list of a select. */
export function SelectList(props: SelectListProps): React.JSX.Element {
  const list = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const placeList = (event?: Event): void => {
      if (list.current !== null && !(event?.target instanceof Node && list.current.contains(event.target))) {
        place(list.current, props.trigger);
      }
    };
    placeList();
    // The page under it scrolls (the focus brought the select into view) or the window changes size: the list follows.
    addEventListener('scroll', placeList, true);
    addEventListener('resize', placeList);
    return () => {
      removeEventListener('scroll', placeList, true);
      removeEventListener('resize', placeList);
    };
  }, [props.trigger]);
  useLayoutEffect(() => {
    list.current
      ?.querySelector(`#${CSS.escape(entryId(props.id, props.active))}`)
      ?.scrollIntoView({ block: 'nearest' });
  }, [props.active, props.id]);
  return createPortal(
    <div
      ref={list}
      id={props.id}
      role="listbox"
      className={[styles['list'], props.code ? styles['code'] : undefined].filter(Boolean).join(' ')}
      aria-labelledby={props.labelledBy}
      aria-label={props.labelledBy === undefined ? props.label : undefined}
      tabIndex={-1}
      onMouseDown={(event) => {
        // The focus stays on the select.
        event.preventDefault();
      }}
    >
      {props.entries.map((entry, index) => (
        <div
          key={entry.value}
          id={entryId(props.id, index)}
          role="option"
          className={styles['entry']}
          data-value={entry.value}
          data-active={index === props.active ? 'true' : undefined}
          data-separated={entry.separated === true ? 'true' : undefined}
          data-muted={entry.muted === true ? 'true' : undefined}
          aria-selected={index === props.chosen}
          aria-disabled={entry.disabled ? true : undefined}
          onMouseMove={() => {
            if (!entry.disabled && index !== props.active) {
              props.onHover(index);
            }
          }}
          onClick={() => {
            if (!entry.disabled) {
              props.onChoose(index);
            }
          }}
        >
          {entry.start}
          <span className={styles['entry-label']}>{entry.label}</span>
          {index === props.chosen ? <TickMark className={styles['tick']} /> : null}
        </div>
      ))}
    </div>,
    hostOf(props.trigger),
  );
}
