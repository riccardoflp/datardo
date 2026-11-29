/**
 * A list to pick from in a question (`runner.ask`): one item (radio buttons) or many (checkboxes), with a filter field
 * once it has more than 8 items.
 */
import type { FieldValue, FieldView } from '../../features/runner/ask';
import { runnerText } from '../../features/runner/text';
import { Checkbox } from '../components/checkbox';
import { TextInput } from '../components/field';
import { RadioGroup } from '../components/radio-group';
import { autoFocusAttribute } from '../shell/dialog';
import styles from './runner.module.css';
import { colorAttributes } from '../components/color';

/** The name of a choice: its color, its label and what it says more. */
function ChoiceLabel({ choice }: { readonly choice: FieldView['choices'][number] }): React.JSX.Element {
  return (
    <>
      {choice.color === undefined ? null : (
        <span className={styles['swatch']} {...colorAttributes(choice.color)} aria-hidden="true" />
      )}
      <span>{choice.label}</span>
      {choice.description === undefined ? null : <span className={styles['muted']}>{choice.description}</span>}
    </>
  );
}

/** What the list is given. */
export interface ChoiceListProps {
  readonly shown: FieldView;
  readonly first: boolean;
  readonly filter: string;
  readonly onFilter: (text: string) => void;
  readonly onChange: (value: FieldValue) => void;
  readonly onAnswer: () => void;
}

/** The list of a field to pick one or many from. */
export function ChoiceList({ shown, first, filter, onFilter, onChange, onAnswer }: ChoiceListProps): React.JSX.Element {
  const { field } = shown;
  const many = field.kind === 'pick-many';
  const picked: readonly string[] = Array.isArray(shown.value)
    ? shown.value
    : typeof shown.value === 'string'
      ? [shown.value]
      : [];
  const focusFirst = first && !shown.filtered;
  return (
    <fieldset className={styles['choices']}>
      <legend className={styles['legend']}>{field.label}</legend>
      {shown.filtered ? (
        <TextInput
          type="search"
          aria-label={runnerText.filterChoices(field.label)}
          value={filter}
          onChange={(event) => {
            onFilter(event.target.value);
          }}
          {...(first ? { [autoFocusAttribute]: '' } : {})}
        />
      ) : null}
      {shown.choices.length === 0 ? <p className={styles['text']}>{runnerText.noChoiceMatches}</p> : null}
      {many ? (
        <div className={styles['choiceList']}>
          {shown.choices.map((choice, index) => {
            const checked = picked.includes(choice.value);
            return (
              <label key={choice.value} className={styles['choice']}>
                <Checkbox
                  checked={checked}
                  value={choice.value}
                  {...(choice.element === undefined ? {} : { 'data-feature': choice.element })}
                  onChange={() => {
                    onChange(checked ? picked.filter((value) => value !== choice.value) : [...picked, choice.value]);
                  }}
                  {...(focusFirst && (checked || (picked.length === 0 && index === 0))
                    ? { [autoFocusAttribute]: '' }
                    : {})}
                />
                <ChoiceLabel choice={choice} />
              </label>
            );
          })}
        </div>
      ) : (
        <div
          className={styles['choiceList']}
          onDoubleClick={(event) => {
            if (event.target instanceof Element && event.target.closest('label') !== null) {
              onAnswer();
            }
          }}
        >
          <RadioGroup
            label={field.label}
            direction="column"
            value={picked[0]}
            choices={shown.choices.map((choice, index) => ({
              value: choice.value,
              label: <ChoiceLabel choice={choice} />,
              ...(choice.element === undefined ? {} : { element: choice.element }),
              ...(focusFirst && (picked[0] === choice.value || (picked.length === 0 && index === 0))
                ? { data: { [autoFocusAttribute]: '' } }
                : {}),
            }))}
            onChange={onChange}
          />
        </div>
      )}
    </fieldset>
  );
}
