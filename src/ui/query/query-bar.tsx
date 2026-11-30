/**
 * The query bar of a collection tab (`query.bar`), as the board Query A of D90 draws it. Above the table, two rows:
 * the mode switch, **Filter**, the run button and **Reset**, the toggle of the query's place; then **Sort**,
 * **Project**, **Skip**, **Limit**, and the tools **Options**, **Builder**, **Queries**, **Explain**, **Code** and `⋯`
 * (**Update many…**, **Delete many…**), which go under the fields when the row does not fit; the row of **Collation**
 * and **Hint** when **Options** opened it (`query.find-options`); the builder when open; the error line. Every field
 * has its name above it. In the query pane at the right of the table (`query.position`) the same controls are one
 * under the other. Every part keeps its place in the page in both layouts, so that moving the query keeps the focus
 * and the cursor. While a cell or a column header of the table is dragged, the zones of `query.drag` cover the fields.
 * From 400 ms after a query started, the run button reads **Cancel** (`runner.cancel`); in the Schema and Chart
 * sections, in place of **Analyze** and **Draw**.
 */
import { useEffect } from 'react';
import { view, type BarField } from '../../features/query/bar';
import { view as dragView } from '../../features/query/drag';
import { BarFields, type FieldsInput } from './bar-fields';
import { BarButtons, MoreButton, type RunInstead } from './bar-buttons';
import type { CollectionRef } from './collection-reads';
import type { CollectionTab } from './collection-store';
import { draggedOver, endDrag, useDragged } from './drag-data';
import { ErrorLine } from './error-line';
import { ModeSwitch } from './mode-switch';
import { QueryBuilder } from './query-builder';
import { cancelAfterMs, useHeldFor } from './held-for';
import { useQueryPlace } from './query-layout';
import styles from './query-bar.module.css';

export type { RunInstead } from './bar-buttons';

/** A drag ends however it ends: dropped, let go outside a zone, or stopped with `Esc`. */
function useDragEnd(): void {
  useEffect(() => {
    const ended = (): void => {
      endDrag();
    };
    window.addEventListener('dragend', ended);
    window.addEventListener('drop', ended);
    return () => {
      window.removeEventListener('dragend', ended);
      window.removeEventListener('drop', ended);
    };
  }, []);
}

/** Some fields of the bar, or nothing when there are none (in Aggregate). */
function Fields({ input, fields }: { readonly input: FieldsInput; readonly fields: readonly BarField[] }) {
  return fields.length === 0 ? null : <BarFields input={{ ...input, fields }} />;
}

/** The query bar. */
export function QueryBar({
  collectionRef,
  collection,
  pipeline,
  instead,
  section,
  writable,
}: {
  readonly collectionRef: CollectionRef;
  readonly collection: CollectionTab;
  /** The pipeline editor of the aggregate area, drawn under the row in Aggregate. */
  readonly pipeline?: React.ReactNode;
  /** What the run button and `Enter` start in place of the query. */
  readonly instead?: RunInstead;
  /** The section the bar is in: only the Documents section has **Explain**, **Code** and the writes. */
  readonly section?: 'documents' | 'schema' | 'chart';
  /** The collection can be changed: not a view, not through a read-only connection. */
  readonly writable?: boolean;
}): React.JSX.Element {
  const place = useQueryPlace();
  const busy = instead === undefined ? collection.running : instead.running === true;
  const cancelling = useHeldFor(busy, cancelAfterMs);
  const bar = view({
    query: collection.query,
    running: instead === undefined && cancelling,
    ...(section === undefined ? {} : { section }),
    ...(writable === undefined ? {} : { writable }),
    place,
  });
  const what = useDragged();
  useDragEnd();
  const dragged =
    what === undefined || bar.pipeline
      ? undefined
      : { what, zones: dragView({ dragged: what, texts: collection.query.texts }) };
  const input: FieldsInput = {
    collectionRef,
    collection,
    fields: [],
    ...(dragged === undefined ? {} : { dragged }),
    ...(instead === undefined ? {} : { run: instead.run }),
  };
  const buttons = {
    collectionRef,
    instead: instead === undefined ? undefined : { ...instead, running: cancelling },
  };
  return (
    <div
      className={styles['bar']}
      role="search"
      data-feature="query.bar@query-bar"
      data-side={bar.side}
      data-mode={bar.pipeline ? 'aggregate' : 'find'}
      onDragEnter={(event) => {
        draggedOver(event.dataTransfer);
      }}
    >
      <div className={styles['mode']}>
        <ModeSwitch mode={bar.mode} collectionRef={collectionRef} />
      </div>
      <Fields input={input} fields={bar.fields.filter((field) => field.field === 'filter')} />
      <BarButtons buttons={bar.run} className={styles['run-group'] ?? ''} {...buttons} />
      <BarButtons buttons={[bar.toggle]} className={styles['toggle'] ?? ''} {...buttons} />
      <div className={styles['options']}>
        {bar.fields.length <= 1 ? null : (
          <div className={styles['fields']}>
            <Fields input={input} fields={bar.fields.filter((field) => field.field !== 'filter')} />
          </div>
        )}
        <div className={styles['tools']}>
          <BarButtons buttons={bar.tools} className={styles['tool-buttons'] ?? ''} {...buttons} />
          {bar.more === undefined ? null : (
            <MoreButton more={bar.more} writes={bar.writes} collectionRef={collectionRef} />
          )}
        </div>
        {bar.optionFields.length === 0 ? null : (
          <div className={styles['option-row']} data-feature="query.find-options@query-bar">
            <Fields input={input} fields={bar.optionFields} />
          </div>
        )}
      </div>
      {bar.builderOpen ? <QueryBuilder collectionRef={collectionRef} collection={collection} /> : null}
      {bar.pipeline ? <div className={styles['pipeline']}>{pipeline}</div> : null}
      {bar.errorLine === undefined ? null : (
        <ErrorLine key={bar.errorLine.message} line={bar.errorLine} collectionRef={collectionRef} />
      )}
    </div>
  );
}
