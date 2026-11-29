/**
 * The select of the kit (D88, D90): drawn by Datardo, never the system's. A box like a field, 28 px high, with the name
 * of the chosen entry and a chevron; its list opens under it with the chosen entry ticked, and typing finds an entry
 * (`select-keys.ts`). It is the select-only combobox of the WAI-ARIA Authoring Practices: a `combobox` that keeps the
 * focus and a `listbox` of `option`s. The value of the chosen entry is in `data-value`, for the tests.
 */
import { useId, useRef, useState, type ButtonHTMLAttributes, type ReactNode, type Ref } from 'react';
import { useFieldIds, type FieldFace } from './field';
import { ChevronMark } from './marks';
import { selectKey, typeaheadMs } from './select-keys';
import { entryId, SelectList } from './select-list';
import styles from './select.module.css';
import { useOpenList } from './use-open-list';

/** One entry of a select. */
export interface SelectOption<Value extends string = string> {
  readonly value: Value;
  readonly label: string;
  readonly disabled?: boolean;
  /** Drawn before the name, in the select and in its list: the dot of a color, an icon. */
  readonly start?: ReactNode;
  /** A line above it, which sets it apart from the entries before it. */
  readonly separated?: boolean;
  /** In the muted color: an entry that does something more (**Custom color…**). */
  readonly muted?: boolean;
}

/** What a select is given: what a `<button>` takes, its entries, the chosen one and what a choice does. */
export interface SelectProps<Value extends string> extends Omit<
  ButtonHTMLAttributes<HTMLButtonElement>,
  'value' | 'onChange' | 'children' | 'type'
> {
  readonly value: Value | undefined;
  readonly options: readonly SelectOption<Value>[];
  readonly onChange: (value: Value) => void;
  /** Shown when no entry is chosen. */
  readonly placeholder?: string;
  readonly invalid?: boolean;
  readonly face?: FieldFace;
  readonly ref?: Ref<HTMLButtonElement>;
}

/** The ids and the name the select and its list take, from its field or its own attributes. */
function useNames(props: { readonly id?: string | undefined; readonly 'aria-label'?: string | undefined }): {
  readonly id: string;
  readonly listId: string;
  readonly labelledBy: string | undefined;
  readonly describedBy: string | undefined;
  readonly invalid: boolean;
} {
  const field = useFieldIds();
  const listId = useId();
  const ownId = useId();
  const id = props.id ?? field?.id ?? ownId;
  const labelled = props['aria-label'] === undefined && field !== undefined ? field.labelId : undefined;
  return { id, listId, labelledBy: labelled, describedBy: field?.describedBy, invalid: field?.invalid ?? false };
}

/** A select of the kit. */
export function Select<Value extends string>(props: SelectProps<Value>): React.JSX.Element {
  const { value, options, onChange, placeholder, invalid, face = 'text', className, ref, disabled, ...rest } = props;
  const names = useNames(props);
  const [trigger, setTrigger] = useState<HTMLButtonElement | null>(null);
  const chosen = options.findIndex((option) => option.value === value);
  const [active, setActive] = useState(-1);
  const typed = useRef({ text: '', at: 0 });
  const list = useOpenList(trigger);
  const choose = (index: number): void => {
    const option = options[index];
    list.close();
    if (option !== undefined && !option.disabled && option.value !== value) {
      onChange(option.value);
    }
  };
  const onKeyDown = (event: React.KeyboardEvent<HTMLButtonElement>): void => {
    if (event.ctrlKey || event.metaKey || disabled === true) {
      return;
    }
    const now = Date.now();
    const kept = now - typed.current.at > typeaheadMs ? '' : typed.current.text;
    const entries = options.map((option) => ({ label: option.label, disabled: option.disabled === true }));
    const result = selectKey({
      key: event.key,
      altKey: event.altKey,
      open: list.open,
      active,
      chosen,
      entries,
      typed: kept,
    });
    typed.current = { text: result.typed, at: now };
    if (result.handled) {
      event.preventDefault();
    }
    const step = result.step;
    if (step.kind === 'open' || step.kind === 'move') {
      setActive(step.active);
      list.show();
    } else if (step.kind === 'choose') {
      choose(step.index);
    } else if (step.kind === 'close') {
      list.close();
    }
  };
  const shown = options[chosen];
  return (
    <>
      <button
        {...rest}
        ref={(element) => {
          setTrigger(element);
          if (typeof ref === 'function') {
            ref(element);
          } else if (ref !== null && ref !== undefined) {
            ref.current = element;
          }
        }}
        id={names.id}
        type="button"
        role="combobox"
        disabled={disabled}
        className={[styles['select'], face === 'code' ? styles['code'] : undefined, className]
          .filter(Boolean)
          .join(' ')}
        aria-haspopup="listbox"
        aria-expanded={list.open}
        aria-controls={list.open ? names.listId : undefined}
        aria-activedescendant={list.open && active !== -1 ? entryId(names.listId, active) : undefined}
        aria-labelledby={rest['aria-labelledby'] ?? names.labelledBy}
        aria-describedby={rest['aria-describedby'] ?? names.describedBy}
        aria-invalid={invalid === true || names.invalid ? true : undefined}
        data-value={value ?? ''}
        onClick={() => {
          if (list.open) {
            list.close();
          } else {
            setActive(chosen === -1 ? 0 : chosen);
            list.show();
          }
        }}
        onKeyDown={onKeyDown}
        onBlur={list.close}
      >
        <span className={styles['value']}>
          {shown?.start}
          <span className={shown === undefined ? styles['placeholder'] : styles['value-label']}>
            {shown?.label ?? placeholder ?? ''}
          </span>
        </span>
        <ChevronMark className={styles['chevron']} />
      </button>
      {list.open && trigger !== null ? (
        <SelectList
          id={names.listId}
          trigger={trigger}
          entries={options.map((option) => ({ ...option, disabled: option.disabled === true }))}
          chosen={chosen}
          active={active}
          code={face === 'code'}
          labelledBy={
            rest['aria-labelledby'] ?? names.labelledBy ?? (rest['aria-label'] === undefined ? names.id : undefined)
          }
          label={rest['aria-label']}
          onHover={setActive}
          onChoose={choose}
        />
      ) : null}
    </>
  );
}
