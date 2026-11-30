/**
 * A tree, as the tree pattern of the WAI-ARIA Authoring Practices draws it: an element with the role `tree` and, in
 * order, one `treeitem` for each line shown, its level in `aria-level`. The tree is one stop of `Tab`: the line that
 * can take the focus is the one that had it last, else the selected one, else the first. The keys are the caller's,
 * which says what each does; this component moves the focus and keeps the line with the focus in view.
 */
import { forwardRef, useImperativeHandle, useRef, useState } from 'react';
import styles from './tree.module.css';
import { pointerInside } from './pointer-inside';

/** A line of a tree, as the component needs it. */
export interface TreeRow {
  readonly id: string;
  /** From 1. */
  readonly level: number;
  /** Absent for a line with nothing under it. */
  readonly expanded?: boolean;
  readonly selected: boolean;
  /** Whether the focus can be on it. */
  readonly focusable: boolean;
  /** Its accessible name. */
  readonly label: string;
  readonly dimmed?: boolean;
  readonly tone?: 'quiet' | 'error';
  /** Whether it can be dragged: what a drag carries and where it is dropped are the tree's `drag`. */
  readonly draggable?: boolean;
  /** The identifier of the line's element, written whole by the caller (`data-feature`). */
  readonly element?: string;
}

/** What a tree is given. */
export interface TreeProps<Row extends TreeRow> {
  readonly label: string;
  /** Whether several lines can be selected together (`aria-multiselectable`). */
  readonly multiselectable?: boolean;
  /** The identifier of the tree's element, written whole by the caller (`data-feature`). */
  readonly element?: string;
  readonly rows: readonly Row[];
  /** The line that had the focus last. */
  readonly focus: string | undefined;
  readonly onFocusRow: (row: Row) => void;
  readonly onKeyDown: (event: React.KeyboardEvent, row: Row) => void;
  readonly onClick: (event: React.MouseEvent, row: Row) => void;
  readonly onDoubleClick: (event: React.MouseEvent, row: Row) => void;
  readonly onContextMenu: (event: React.MouseEvent, row: Row) => void;
  /** What dragging its lines does; none when no line is dragged. */
  readonly drag?: TreeDrag<Row>;
  /** What is drawn inside a line. */
  readonly renderRow: (row: Row) => React.ReactNode;
}

/** Where a line dragged is over: the line highlighted as the one that takes it, and what a screen reader hears. */
export interface DropPlace {
  readonly highlight: string;
  readonly spoken: string;
}

/** What dragging the lines of a tree does, as the caller says it. */
export interface TreeDrag<Row extends TreeRow> {
  /**
   * A line starts being dragged: what the system's drag carries as text, its effect, and whether the drag is refused
   * (the pointer refuses everywhere, `refused` is called if it ends over a line that would take it).
   */
  readonly start: (row: Row) => { readonly text: string; readonly effect: 'copy' | 'move'; readonly refused: boolean };
  /** Where the line dragged would go on `onto`; none when `onto` takes no drop. */
  readonly over: (dragged: Row, onto: Row) => DropPlace | undefined;
  readonly drop: (dragged: Row, onto: Row) => void;
  /** A refused drag let go over a line that would take it. */
  readonly refused?: (dragged: Row) => void;
  /** The drag ended, dropped or not. */
  readonly end?: () => void;
}

/** What the caller can ask of a tree. */
export interface TreeHandle {
  /** Puts the focus on a line and scrolls it into view. */
  readonly focusRow: (id: string) => void;
  /** Scrolls a line into view without moving the focus. */
  readonly revealRow: (id: string) => void;
  /** The element of a line, where a menu opens. */
  readonly elementOf: (id: string) => HTMLElement | undefined;
}

/** The line `Tab` enters the tree on. */
function tabStopOf(rows: readonly TreeRow[], focus: string | undefined): string | undefined {
  const focusable = rows.filter((row) => row.focusable);
  return focusable.find((row) => row.id === focus)?.id ?? focusable.find((row) => row.selected)?.id ?? focusable[0]?.id;
}

/** What a drag being over the tree draws: the line that takes it, and what a screen reader hears. */
interface DragShown {
  readonly highlight?: string;
  readonly spoken?: string;
}

/**
 * What makes a line dragged, and a target of the lines dragged: the line dragged is kept between the events, and the
 * line it would go to is highlighted while the pointer is on a line that takes it.
 */
function useDragRows<Row extends TreeRow>(drag: TreeDrag<Row> | undefined) {
  const dragged = useRef<{ row: Row; effect: 'copy' | 'move'; refused: boolean } | undefined>(undefined);
  const lastOver = useRef<Row | undefined>(undefined);
  const [shown, setShown] = useState<DragShown>({});
  const ended = (): void => {
    dragged.current = undefined;
    lastOver.current = undefined;
    setShown({});
    drag?.end?.();
  };
  const rowProps = (row: Row): React.HTMLAttributes<HTMLDivElement> & { readonly draggable?: true } => {
    if (drag === undefined) {
      return {};
    }
    /** A drag entering or moving over the line: it takes the drop, highlighted, or shows the pointer that refuses. */
    const over = (event: React.DragEvent): void => {
      const from = dragged.current;
      if (from === undefined) {
        return;
      }
      const place = drag.over(from.row, row);
      lastOver.current = place === undefined ? undefined : row;
      if (place === undefined || from.refused) {
        event.dataTransfer.dropEffect = 'none';
        setShown((before) => (before.highlight === undefined ? before : {}));
        return;
      }
      event.preventDefault();
      event.dataTransfer.dropEffect = from.effect;
      setShown((before) =>
        before.highlight === place.highlight ? before : { highlight: place.highlight, spoken: place.spoken },
      );
    };
    return {
      ...(row.draggable === true
        ? {
            draggable: true,
            onDragStart: (event: React.DragEvent) => {
              const started = drag.start(row);
              dragged.current = { row, effect: started.effect, refused: started.refused };
              event.dataTransfer.effectAllowed = started.refused ? 'none' : started.effect;
              event.dataTransfer.setData('text/plain', started.text);
            },
            onDragEnd: () => {
              const from = dragged.current;
              const onto = lastOver.current;
              if (from?.refused === true && onto !== undefined) {
                drag.refused?.(from.row);
              }
              ended();
            },
          }
        : {}),
      onDragEnter: (event: React.DragEvent) => {
        over(event);
      },
      onDragOver: (event: React.DragEvent) => {
        over(event);
      },
      onDrop: (event: React.DragEvent) => {
        const from = dragged.current;
        if (from !== undefined && !from.refused && drag.over(from.row, row) !== undefined) {
          event.preventDefault();
          drag.drop(from.row, row);
        }
        ended();
      },
    };
  };
  const leave = (event: React.DragEvent<HTMLElement>): void => {
    if (event.relatedTarget instanceof Node && event.currentTarget.contains(event.relatedTarget)) {
      return;
    }
    setShown({});
    // A drop that nothing takes, a refused drag's, leaves the line it is on just before the drag ends: the line is
    // kept, for the drag's end to say why nothing was dropped.
    const inside = pointerInside(event);
    if (!inside || event.relatedTarget !== null) {
      lastOver.current = undefined;
    }
  };
  return { rowProps, shown, leave };
}

function TreeOf<Row extends TreeRow>(props: TreeProps<Row>, ref: React.ForwardedRef<TreeHandle>): React.JSX.Element {
  const elements = useRef(new Map<string, HTMLElement>());
  const dragging = useDragRows(props.drag);
  useImperativeHandle(
    ref,
    () => ({
      focusRow: (id) => {
        const element = elements.current.get(id);
        element?.focus();
        element?.scrollIntoView({ block: 'nearest' });
      },
      revealRow: (id) => {
        elements.current.get(id)?.scrollIntoView({ block: 'nearest' });
      },
      elementOf: (id) => elements.current.get(id),
    }),
    [],
  );
  const tabStop = tabStopOf(props.rows, props.focus);
  return (
    <>
      <div
        role="tree"
        aria-label={props.label}
        {...(props.multiselectable === true ? { 'aria-multiselectable': true } : {})}
        {...(props.element === undefined ? {} : { 'data-feature': props.element })}
        className={styles['tree']}
        onDragLeave={dragging.leave}
      >
        {props.rows.map((row) => (
          <div
            key={row.id}
            ref={(element) => {
              if (element === null) {
                elements.current.delete(row.id);
              } else {
                elements.current.set(row.id, element);
              }
            }}
            role="treeitem"
            data-row={row.id}
            aria-level={row.level}
            aria-label={row.label}
            aria-selected={row.selected}
            {...(row.expanded === undefined ? {} : { 'aria-expanded': row.expanded })}
            tabIndex={row.id === tabStop ? 0 : row.focusable ? -1 : undefined}
            className={styles['row']}
            style={{ paddingInlineStart: `calc(${String(row.level - 1)} * var(--space-3) + var(--space-1))` }}
            data-dimmed={row.dimmed === true ? 'true' : undefined}
            data-tone={row.tone}
            {...(row.element === undefined ? {} : { 'data-feature': row.element })}
            data-drop-target={dragging.shown.highlight === row.id ? 'true' : undefined}
            {...dragging.rowProps(row)}
            onFocus={(event) => {
              if (event.target === event.currentTarget) {
                props.onFocusRow(row);
              }
            }}
            onKeyDown={(event) => {
              if (event.target === event.currentTarget) {
                props.onKeyDown(event, row);
              }
            }}
            onClick={(event) => {
              props.onClick(event, row);
            }}
            onDoubleClick={(event) => {
              props.onDoubleClick(event, row);
            }}
            onContextMenu={(event) => {
              props.onContextMenu(event, row);
            }}
          >
            {props.renderRow(row)}
          </div>
        ))}
      </div>
      {props.drag === undefined ? null : (
        <div role="status" className={styles['spoken']}>
          {dragging.shown.spoken ?? ''}
        </div>
      )}
    </>
  );
}

/** A tree of lines. */
export const Tree = forwardRef(TreeOf) as <Row extends TreeRow>(
  props: TreeProps<Row> & { readonly ref?: React.Ref<TreeHandle> },
) => React.JSX.Element;
