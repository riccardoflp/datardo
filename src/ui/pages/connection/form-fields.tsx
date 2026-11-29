/**
 * The controls of the connection form (`connection.form`): a text field, a checkbox and a list, each drawn from its
 * `FieldView` with the kit (D88): its label above it, its placeholder, its hint under it, its mark and **Browse…**
 * beside a file.
 */
import { useId } from 'react';
import type { ChoiceView, FieldName, FieldView } from '../../../features/connection/form';
import { Button } from '../../components/button';
import { Checkbox } from '../../components/checkbox';
import { Field, TextInput } from '../../components/field';
import { Select } from '../../components/select';
import styles from './connection-pages.module.css';

/** What every control is given: its name, and how it is shown (absent: not shown). */
interface ControlProps {
  readonly name: FieldName;
  readonly field: FieldView | undefined;
}

/** A text field, or a password field; `Enter` saves. */
export function TextField(
  props: ControlProps & {
    readonly value: string;
    readonly secret?: boolean;
    readonly onChange: (value: string) => void;
    readonly onEnter: () => void;
    readonly onBlur?: () => void;
    readonly onBrowse?: () => void;
    /** The id of a `datalist` the field offers. */
    readonly list?: string;
  },
): React.JSX.Element | null {
  const field = props.field;
  if (field === undefined) {
    return null;
  }
  return (
    <Field label={field.label} hint={field.hint}>
      <div className={styles['row']}>
        <TextInput
          type={props.secret === true ? 'password' : 'text'}
          autoComplete="off"
          spellCheck={false}
          list={props.list}
          value={props.value}
          placeholder={field.placeholder}
          disabled={field.disabled}
          data-field={props.name}
          data-feature={field.element}
          invalid={field.marked}
          onChange={(event) => {
            props.onChange(event.target.value);
          }}
          onBlur={props.onBlur}
          onKeyDown={(event) => {
            if (event.key === 'Enter') {
              event.preventDefault();
              props.onEnter();
            }
          }}
        />
        {field.browse === undefined || props.onBrowse === undefined ? null : (
          <Button disabled={field.disabled} onClick={props.onBrowse}>
            {field.browse.label}
          </Button>
        )}
      </div>
    </Field>
  );
}

/** A checkbox, with its hint under it. */
export function CheckField(
  props: ControlProps & { readonly checked: boolean; readonly onChange: (checked: boolean) => void },
): React.JSX.Element | null {
  const id = useId();
  const field = props.field;
  if (field === undefined) {
    return null;
  }
  return (
    <div className={styles['field']}>
      <Checkbox
        label={field.label}
        checked={props.checked}
        disabled={field.disabled}
        data-field={props.name}
        data-feature={field.element}
        aria-describedby={field.hint === undefined ? undefined : `${id}-hint`}
        onChange={props.onChange}
      />
      {field.hint === undefined ? null : (
        <p id={`${id}-hint`} className={styles['hint']}>
          {field.hint}
        </p>
      )}
    </div>
  );
}

/** A list to choose from. */
export function ChoiceField(
  props: ControlProps & {
    readonly value: string;
    readonly choices: readonly ChoiceView[];
    readonly onChange: (value: string) => void;
  },
): React.JSX.Element | null {
  const field = props.field;
  if (field === undefined) {
    return null;
  }
  const options = [
    ...(field.placeholder === undefined ? [] : [{ value: '', label: field.placeholder }]),
    ...props.choices.map((choice) => ({ value: choice.value, label: choice.label })),
  ];
  return (
    <Field label={field.label}>
      <Select
        value={props.value}
        options={options}
        disabled={field.disabled}
        data-field={props.name}
        data-feature={field.element}
        invalid={field.marked}
        onChange={props.onChange}
      />
    </Field>
  );
}
