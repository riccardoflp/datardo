/**
 * The fields of the query bar (`query.bar`): **Filter**, **Sort**, **Project** and **Collation** are Datardo's editor
 * of mongosh text (`query.highlight`, and `query.autocomplete` but in **Collation**); **Skip** and **Limit** take
 * digits only; **Hint** suggests the names of the indexes. `Ctrl+Enter` runs the query from any of them, `Enter` from
 * all but **Filter**. Each field's tooltip says what it takes. **Project** whose text was not run yet is marked *not
 * applied*: its outline dashed, the badge beside its name (`query.drag`). While something of the table is dragged,
 * the zones of `query.drag` cover **Filter**, **Sort** and **Project**; in the query pane those over **Filter** go two
 * by two.
 */
import { Badge } from '../components/badge';
import { TextInput } from '../components/field';
import { Tooltip } from '../components/tooltip';
import { filterMostHeight, type BarField } from '../../features/query/bar';
import type { DragView, Dragged } from '../../features/query/drag';
import type { FieldHint } from '../../features/query/field-hints';
import { MongoshEditor } from '../components/editor/mongosh-editor';
import { editField, runFromBar } from './bar-actions';
import { readHints, type CollectionRef } from './collection-reads';
import type { CollectionTab } from './collection-store';
import { DropZones } from './drop-zones';
import { HintField } from './hint-field';
import styles from './query-bar.module.css';

/** What the fields are drawn with. */
export interface FieldsInput {
  readonly collectionRef: CollectionRef;
  readonly collection: CollectionTab;
  readonly fields: readonly BarField[];
  readonly dragged?: { readonly what: Dragged; readonly zones: DragView };
  /** What `Enter` and `Ctrl+Enter` start in place of the query. */
  readonly run?: () => void;
}

function runOf(input: FieldsInput): () => void {
  return (
    input.run ??
    (() => {
      runFromBar(input.collectionRef);
    })
  );
}

function DigitsField({ field, input }: { readonly field: BarField; readonly input: FieldsInput }) {
  const { collectionRef } = input;
  return (
    <TextInput
      face="code"
      type="text"
      inputMode="numeric"
      aria-label={field.label}
      placeholder={field.placeholder}
      value={field.text}
      aria-invalid={field.invalid ? true : undefined}
      data-field={field.field}
      onChange={(event) => {
        editField(collectionRef, field.field, event.target.value);
      }}
      onKeyDown={(event) => {
        if (event.key === 'Enter') {
          event.preventDefault();
          runOf(input)();
        }
      }}
    />
  );
}

function hintsOf(collection: CollectionTab): readonly FieldHint[] {
  return collection.hints.kind === 'read' ? collection.hints.fields : [];
}

/** What the suggestions of a field are for: a collation is a document of its own, with no field of the collection. */
function kindOf(field: BarField): 'filter' | 'sort' | 'project' | 'document' {
  switch (field.field) {
    case 'sort':
    case 'project':
      return field.field;
    case 'collation':
      return 'document';
    case 'filter':
    case 'skip':
    case 'limit':
    case 'hint':
      return 'filter';
  }
}

function TextField({ field, input }: { readonly field: BarField; readonly input: FieldsInput }): React.JSX.Element {
  const { collectionRef, collection } = input;
  const kind = kindOf(field);
  const flash = collection.flash?.field === field.field ? collection.flash.at : undefined;
  return (
    <MongoshEditor
      label={field.label}
      field={field.field}
      placeholder={field.placeholder}
      text={field.text}
      kind={kind}
      fields={field.field === 'collation' ? [] : hintsOf(collection)}
      multiline={field.multiline}
      {...(field.multiline ? { maxHeight: filterMostHeight } : {})}
      invalid={field.invalid}
      {...(flash === undefined ? {} : { flash })}
      {...(field.field === 'filter' ? { focusRequest: collection.focusFilter } : {})}
      onChange={(written) => {
        editField(collectionRef, field.field, written);
      }}
      onRun={runOf(input)}
      onNeedFields={() => {
        void readHints(collectionRef);
      }}
    />
  );
}

/** The box to type in of a field. */
function FieldControl({ field, input }: { readonly field: BarField; readonly input: FieldsInput }): React.JSX.Element {
  if (field.digitsOnly) {
    return <DigitsField field={field} input={input} />;
  }
  if (field.field === 'hint') {
    return (
      <HintField field={field} collectionRef={input.collectionRef} collection={input.collection} onRun={runOf(input)} />
    );
  }
  return <TextField field={field} input={input} />;
}

function zonesOf(field: BarField, dragged: FieldsInput['dragged']) {
  if (dragged === undefined) {
    return undefined;
  }
  switch (field.field) {
    case 'filter':
      return dragged.zones.filter;
    case 'sort':
      return dragged.zones.sort;
    case 'project':
      return dragged.zones.project;
    case 'skip':
    case 'limit':
    case 'collation':
    case 'hint':
      return undefined;
  }
}

/**
 * The fields, each in its box with its name above it (D90), its tooltip saying what it takes, and the zones over it
 * while something is dragged.
 */
export function BarFields({ input }: { readonly input: FieldsInput }): React.JSX.Element {
  return (
    <>
      {input.fields.map((field) => {
        const zones = zonesOf(field, input.dragged);
        return (
          <div
            key={field.field}
            className={styles['field']}
            data-field={field.field}
            data-not-applied={field.notApplied === undefined ? undefined : 'true'}
          >
            <span className={styles['label-row']}>
              <span className={styles['label']} aria-hidden="true">
                {field.label}
              </span>
              {field.notApplied === undefined ? null : (
                <Tooltip content={field.notApplied.tip}>
                  <Badge tone="outline" className={styles['not-applied']} data-feature="query.drag@query-bar">
                    {field.notApplied.label}
                  </Badge>
                </Tooltip>
              )}
            </span>
            <div className={styles['box']} title={field.tip}>
              <FieldControl field={field} input={input} />
              {zones === undefined || input.dragged === undefined ? null : (
                <DropZones zones={zones} dragged={input.dragged.what} collectionRef={input.collectionRef} />
              )}
            </div>
          </div>
        );
      })}
    </>
  );
}
