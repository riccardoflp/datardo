/**
 * The parts of the index dialog (`index.dialog`): **Fields**, one row per field with its direction or type, its
 * weight and **↑ ↓ ✕**; **Options**, each typed value ticking its box; and the **Text**, the keys and options as
 * `createIndex` takes them.
 */
import { ttlUnits, type TtlUnit } from '../../../features/index/change-plan';
import type { IndexDialogState, IndexDialogView, IndexForm, FieldRow } from '../../../features/index/dialog';
import { withTtlTyped, withTyped } from '../../../features/index/dialog';
import { typedInput } from '../../../features/index/parts/typed-input';
import { text } from '../../../features/index/text';
import type { FieldHint } from '../../../features/query/field-hints';
import { Button } from '../../components/button';
import { Checkbox } from '../../components/checkbox';
import { MongoshEditor } from '../../components/editor/mongosh-editor';
import { Field, TextInput } from '../../components/field';
import { IconButton } from '../../components/icon-button';
import { Select } from '../../components/select';
import styles from './index.module.css';

/** What a part of the dialog is given. */
export interface DialogPartProps {
  readonly state: IndexDialogState;
  readonly shown: IndexDialogView;
  readonly fields: readonly FieldHint[];
  readonly change: (state: IndexDialogState) => void;
  readonly save: () => void;
}

const fieldList = 'index-dialog-fields';

function withRows(props: DialogPartProps, rows: readonly FieldRow[]): void {
  props.change({ ...props.state, form: { ...props.state.form, rows } });
}

function moved(rows: readonly FieldRow[], at: number, by: -1 | 1): readonly FieldRow[] {
  const other = at + by;
  const next = [...rows];
  const [here, there] = [next[at], next[other]];
  if (here === undefined || there === undefined) {
    return rows;
  }
  next[at] = there;
  next[other] = here;
  return next;
}

function RowButtons({ props, at }: { readonly props: DialogPartProps; readonly at: number }): React.JSX.Element {
  const rows = props.state.form.rows;
  const locked = props.shown.locked;
  return (
    <>
      <IconButton
        icon="arrow-up"
        label={text.dialog.up}
        disabled={locked || at === 0}
        onClick={() => {
          withRows(props, moved(rows, at, -1));
        }}
      />
      <IconButton
        icon="arrow-down"
        label={text.dialog.down}
        disabled={locked || at === rows.length - 1}
        onClick={() => {
          withRows(props, moved(rows, at, 1));
        }}
      />
      <IconButton
        icon="close"
        label={text.dialog.remove}
        disabled={locked}
        onClick={() => {
          const left = rows.filter((_row, index) => index !== at);
          withRows(props, left.length === 0 ? [{ field: '', type: '1', weight: '' }] : left);
        }}
      />
    </>
  );
}

function FieldLine({ props, at }: { readonly props: DialogPartProps; readonly at: number }): React.JSX.Element | null {
  const row = props.shown.rows[at];
  if (row === undefined) {
    return null;
  }
  const edit = (part: Partial<FieldRow>): void => {
    withRows(
      props,
      props.state.form.rows.map((each, index) => (index === at ? { ...each, ...part } : each)),
    );
  };
  return (
    <div className={styles['field-row']}>
      <TextInput
        className={styles['grow']}
        aria-label={text.dialog.fieldLabel(at + 1)}
        placeholder={text.dialog.fieldPlaceholder}
        list={fieldList}
        value={row.field}
        disabled={props.shown.locked}
        {...(at === 0 ? { 'data-autofocus': '' } : {})}
        onChange={(event) => {
          edit({ field: event.target.value });
        }}
      />
      <Select
        aria-label={text.dialog.typeLabel(at + 1)}
        value={row.type}
        options={row.types}
        disabled={props.shown.locked}
        onChange={(type) => {
          edit({ type });
        }}
      />
      {row.weighted ? (
        <TextInput
          className={styles['narrow']}
          aria-label={text.dialog.weightLabel(at + 1)}
          placeholder={text.dialog.weightPlaceholder}
          inputMode="numeric"
          value={row.weight}
          disabled={props.shown.locked}
          onChange={(event) => {
            edit({ weight: event.target.value });
          }}
        />
      ) : null}
      <RowButtons props={props} at={at} />
    </div>
  );
}

/** **Fields**: the rows, and **+ Field**. */
export function FieldsPart(props: DialogPartProps): React.JSX.Element {
  return (
    <fieldset className={styles['fieldset']}>
      <legend className={styles['legend']}>{text.dialog.fields}</legend>
      {props.shown.rows.map((_row, at) => (
        // The rows have no identity of their own: their place is what the buttons move.
        <FieldLine key={at} props={props} at={at} />
      ))}
      <datalist id={fieldList}>
        {props.fields.map((field) => (
          <option key={field.path} value={field.path} />
        ))}
      </datalist>
      <div>
        <Button
          weight="plain"
          icon="add"
          title={text.dialog.addFieldHint}
          disabled={props.shown.locked}
          onClick={() => {
            withRows(props, [...props.state.form.rows, { field: '', type: '1', weight: '' }]);
          }}
        >
          {text.dialog.addField}
        </Button>
      </div>
    </fieldset>
  );
}

function withForm(props: DialogPartProps, form: IndexForm): void {
  props.change({ ...props.state, form });
}

function Flag(props: {
  readonly part: DialogPartProps;
  readonly flag: 'unique' | 'sparse' | 'hidden';
  readonly label: string;
  readonly hint: string;
}): React.JSX.Element {
  const form = props.part.state.form;
  return (
    <Checkbox
      label={props.label}
      title={props.hint}
      checked={form[props.flag]}
      disabled={props.part.shown.locked}
      onChange={(checked) => {
        withForm(props.part, { ...form, [props.flag]: checked });
      }}
    />
  );
}

function TtlLine(props: DialogPartProps): React.JSX.Element {
  const form = props.state.form;
  const locked = props.shown.locked;
  return (
    <div className={styles['field-row']}>
      <Checkbox
        label={text.dialog.ttl}
        checked={form.ttl.on}
        disabled={locked}
        onChange={(checked) => {
          withForm(props, { ...form, ttl: { ...form.ttl, on: checked } });
        }}
      />
      <span>{text.dialog.ttlBefore}</span>
      <TextInput
        className={styles['narrow']}
        aria-label={text.dialog.ttlValue}
        inputMode="numeric"
        value={form.ttl.value}
        disabled={locked}
        onChange={(event) => {
          withForm(props, withTtlTyped(form, event.target.value));
        }}
      />
      <Select<TtlUnit>
        aria-label={text.dialog.ttlUnit}
        value={form.ttl.unit}
        options={ttlUnits.map((unit) => ({ value: unit, label: unit }))}
        disabled={locked}
        onChange={(unit) => {
          withForm(props, { ...form, ttl: { ...form.ttl, unit } });
        }}
      />
      <span>{text.dialog.ttlAfter}</span>
    </div>
  );
}

function TickedEditor(props: {
  readonly part: DialogPartProps;
  readonly option: 'partial' | 'collation';
}): React.JSX.Element {
  const form = props.part.state.form;
  const ticked = form[props.option];
  const label = props.option === 'partial' ? text.dialog.partial : text.dialog.collation;
  return (
    <div className={styles['option']}>
      <Checkbox
        label={label}
        checked={ticked.on}
        disabled={props.part.shown.locked}
        onChange={(checked) => {
          withForm(props.part, { ...form, [props.option]: { ...ticked, on: checked } });
        }}
      />
      <MongoshEditor
        label={label}
        field={props.option}
        placeholder={props.option === 'partial' ? text.dialog.partialPlaceholder : text.dialog.collationPlaceholder}
        text={ticked.input.text}
        kind={props.option === 'partial' ? 'filter' : 'index'}
        fields={props.option === 'partial' ? props.part.fields : []}
        multiline={false}
        invalid={ticked.on && ticked.input.parsed.kind === 'invalid'}
        readOnly={props.part.shown.locked}
        onChange={(typed) => {
          withForm(props.part, withTyped(form, props.option, typedInput(typed, Date.now())));
        }}
        onRun={props.part.save}
      />
    </div>
  );
}

function NameLine(props: DialogPartProps): React.JSX.Element {
  const form = props.state.form;
  return (
    <Field label={text.dialog.name}>
      <TextInput
        placeholder={props.shown.namePlaceholder}
        value={form.name}
        disabled={props.shown.locked}
        onChange={(event) => {
          withForm(props, { ...form, name: event.target.value });
        }}
      />
    </Field>
  );
}

function LanguageLine(props: DialogPartProps): React.JSX.Element {
  const form = props.state.form;
  return (
    <Field label={text.dialog.language}>
      <TextInput
        placeholder={text.dialog.languagePlaceholder}
        value={form.language}
        disabled={props.shown.locked}
        onChange={(event) => {
          withForm(props, { ...form, language: event.target.value });
        }}
      />
    </Field>
  );
}

/** **Options**: the name, the flags, TTL, the partial filter, the collation, the language and the others. */
export function OptionsPart(props: DialogPartProps): React.JSX.Element {
  const form = props.state.form;
  return (
    <fieldset className={styles['fieldset']}>
      <legend className={styles['legend']}>{text.dialog.options}</legend>
      <NameLine {...props} />
      <div className={styles['field-row']}>
        <Flag part={props} flag="unique" label={text.dialog.unique} hint={text.dialog.uniqueHint} />
        <Flag part={props} flag="sparse" label={text.dialog.sparse} hint={text.dialog.sparseHint} />
        <Flag part={props} flag="hidden" label={text.dialog.hidden} hint={text.dialog.hiddenHint} />
      </div>
      <TtlLine {...props} />
      <TickedEditor part={props} option="partial" />
      <TickedEditor part={props} option="collation" />
      {props.shown.language ? <LanguageLine {...props} /> : null}
      <div className={styles['option']}>
        <span>{text.dialog.more}</span>
        <MongoshEditor
          label={text.dialog.more}
          field="more"
          placeholder={text.dialog.morePlaceholder}
          text={form.more.text}
          kind="index"
          fields={[]}
          multiline={false}
          invalid={form.more.parsed.kind === 'invalid'}
          readOnly={props.shown.locked}
          onChange={(typed) => {
            withForm(props, { ...form, more: typedInput(typed, Date.now()) });
          }}
          onRun={props.save}
        />
      </div>
    </fieldset>
  );
}

/** **Text**: **Keys** and **Options**, in mongosh syntax. */
export function TextPart(props: DialogPartProps): React.JSX.Element {
  const editor = (input: 'keys' | 'options'): React.JSX.Element => (
    <div className={styles['option']}>
      <span>{input === 'keys' ? text.dialog.keys : text.dialog.options}</span>
      <MongoshEditor
        label={input === 'keys' ? text.dialog.keys : text.dialog.options}
        field={input}
        placeholder={input === 'keys' ? text.dialog.keysPlaceholder : text.dialog.optionsPlaceholder}
        text={props.state[input].text}
        kind="index"
        fields={input === 'keys' ? props.fields : []}
        multiline
        maxHeight={160}
        invalid={props.state[input].parsed.kind === 'invalid'}
        readOnly={props.shown.locked}
        {...(input === 'keys' ? { focusRequest: 1 } : {})}
        onChange={(typed) => {
          props.change({ ...props.state, [input]: typedInput(typed, Date.now()) });
        }}
        onRun={props.save}
      />
    </div>
  );
  return (
    <>
      {editor('keys')}
      {editor('options')}
    </>
  );
}
