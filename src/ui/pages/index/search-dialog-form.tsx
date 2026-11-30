/**
 * The form of the search index dialog (`index.search-dialog`): **Name** and the type; for **Search** the mapping and
 * **Fields**; for **Vector Search** **Path**, **Dimensions**, **Similarity**, **Quantization** and **Filter fields**.
 * Every change rewrites the definition (`index.search-form`).
 */
import {
  switchedType,
  withFieldTicked,
  withMapping,
  withVector,
  type SearchDialogState,
  type SearchDialogView,
  type SearchFieldRow,
} from '../../../features/index/search-dialog';
import type { VectorForm } from '../../../features/index/search-form';
import { text } from '../../../features/index/text';
import { Button } from '../../components/button';
import { Checkbox } from '../../components/checkbox';
import { Field, TextInput } from '../../components/field';
import { Select } from '../../components/select';
import styles from './index.module.css';

/** What a part of the search index dialog is given. */
export interface SearchPartProps {
  readonly state: SearchDialogState;
  readonly shown: SearchDialogView;
  readonly locked: boolean;
  readonly change: (state: SearchDialogState) => void;
}

const vectorPathList = 'search-dialog-vector-paths';

/** **Name** and the type. */
export function NameAndType(props: SearchPartProps): React.JSX.Element {
  const { shown, state } = props;
  return (
    <div className={styles['field-row']}>
      <Field label={text.searchDialog.name} className={styles['grow'] ?? ''}>
        <TextInput
          title={shown.name.hint}
          placeholder={shown.name.placeholder}
          value={shown.name.value}
          disabled={props.locked || shown.name.locked}
          data-autofocus=""
          onChange={(event) => {
            props.change({ ...state, name: event.target.value });
          }}
        />
      </Field>
      <Field label={text.searchDialog.type}>
        <Select<SearchDialogState['type']>
          value={shown.type.value}
          options={[
            { value: 'search', label: text.searchDialog.typeLabels.search },
            { value: 'vectorSearch', label: text.searchDialog.typeLabels.vectorSearch },
          ]}
          disabled={props.locked || shown.type.locked}
          onChange={(type) => {
            props.change(switchedType(state, type));
          }}
        />
      </Field>
    </div>
  );
}

function Boxes(props: {
  readonly legend: string;
  readonly hint: string;
  readonly rows: readonly SearchFieldRow[];
  readonly empty?: string;
  readonly locked: boolean;
  readonly tick: (path: string, on: boolean) => void;
}): React.JSX.Element {
  return (
    <fieldset className={styles['fieldset']} title={props.hint}>
      <legend className={styles['legend']}>{props.legend}</legend>
      {props.empty === undefined ? null : <p className={styles['muted']}>{props.empty}</p>}
      <div className={styles['boxes']}>
        {props.rows.map((row) => (
          <Checkbox
            key={row.path}
            title={row.tooltip}
            label={
              <span className={styles['check']}>
                <span className={styles['code']}>{row.path}</span>
                {row.types.length === 0 ? null : <span className={styles['muted']}>{row.types.join(', ')}</span>}
              </span>
            }
            checked={row.ticked}
            disabled={props.locked || !row.enabled}
            onChange={(checked) => {
              props.tick(row.path, checked);
            }}
          />
        ))}
      </div>
    </fieldset>
  );
}

/** **Dynamic mapping**, **Static mappings** and **Fields**. */
export function SearchPart(props: SearchPartProps): React.JSX.Element {
  const { state, shown } = props;
  return (
    <>
      <div className={styles['field-row']}>
        <Button
          title={text.searchDialog.dynamicHint}
          disabled={props.locked}
          onClick={() => {
            props.change(withMapping(state, 'dynamic'));
          }}
        >
          {text.searchDialog.dynamic}
        </Button>
        <Button
          title={text.searchDialog.staticHint}
          disabled={props.locked}
          onClick={() => {
            props.change(withMapping(state, 'static'));
          }}
        >
          {text.searchDialog.static}
        </Button>
      </div>
      <Boxes
        legend={text.searchDialog.fields}
        hint={text.searchDialog.fieldsHint}
        rows={shown.fields}
        {...(shown.fieldsEmpty === undefined ? {} : { empty: shown.fieldsEmpty })}
        locked={props.locked}
        tick={(path, on) => {
          props.change(withFieldTicked(state, path, on));
        }}
      />
    </>
  );
}

function Choice(props: {
  readonly label: string;
  readonly hint?: string;
  readonly value: string;
  readonly choices: readonly string[];
  readonly locked: boolean;
  readonly pick: (value: string) => void;
}): React.JSX.Element {
  return (
    <Field label={props.label}>
      <Select
        title={props.hint}
        value={props.value}
        options={props.choices.map((choice) => ({ value: choice, label: choice }))}
        disabled={props.locked}
        onChange={props.pick}
      />
    </Field>
  );
}

/** **Path**, **Dimensions**, **Similarity**, **Quantization** and **Filter fields**. */
export function VectorPart(props: SearchPartProps): React.JSX.Element | null {
  const { state, shown } = props;
  const vector = shown.vector;
  if (vector === undefined) {
    return null;
  }
  const set = (change: Partial<VectorForm>): void => {
    props.change(withVector(state, change));
  };
  return (
    <>
      <div className={styles['field-row']}>
        <Field label={text.searchDialog.path} className={styles['grow'] ?? ''}>
          <TextInput
            list={vectorPathList}
            value={vector.path}
            disabled={props.locked}
            onChange={(event) => {
              set({ path: event.target.value });
            }}
          />
          <datalist id={vectorPathList}>
            {vector.paths.map((path) => (
              <option key={path.path} value={path.path} label={path.label} />
            ))}
          </datalist>
        </Field>
        <Field label={text.searchDialog.dimensions}>
          <TextInput
            className={styles['narrow']}
            inputMode="numeric"
            value={vector.numDimensions === undefined ? '' : String(vector.numDimensions)}
            disabled={props.locked}
            onChange={(event) => {
              const typed = Number(event.target.value);
              if (Number.isInteger(typed) && typed > 0) {
                set({ numDimensions: typed });
              }
            }}
          />
        </Field>
        <Choice
          label={text.searchDialog.similarity}
          value={vector.similarity}
          choices={shown.similarities}
          locked={props.locked}
          pick={(similarity) => {
            set({ similarity });
          }}
        />
        <Choice
          label={text.searchDialog.quantization}
          hint={text.searchDialog.quantizationHint}
          value={vector.quantization}
          choices={shown.quantizations}
          locked={props.locked}
          pick={(quantization) => {
            set({ quantization });
          }}
        />
      </div>
      <Boxes
        legend={text.searchDialog.filterFields}
        hint={text.searchDialog.filterFieldsHint}
        rows={vector.filterRows}
        locked={props.locked}
        tick={(path, on) => {
          set({ filters: on ? [...vector.filters, path] : vector.filters.filter((each) => each !== path) });
        }}
      />
    </>
  );
}
