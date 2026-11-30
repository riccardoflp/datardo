/**
 * **Color** of the connection form (`connection.form`): **None**, the eleven presets, the custom color chosen, and
 * **Custom color…**, which opens **Choose a color** (`connection.custom-color@form`) on the color in use; **Apply**
 * puts the color in **Color**, **Cancel** leaves it as it was. The dot of each color is drawn before its name, in the
 * list and in the field (the kit's select, D88).
 */
import { useState } from 'react';
import type { ChoiceView, FieldView } from '../../../features/connection/form';
import { colorOfText, isPresetColor, type ConnectionColor } from '../../../shared/color';
import { ColorDot } from '../../components/color-dot';
import { Field } from '../../components/field';
import { Select, type SelectOption } from '../../components/select';
import { CustomColorDialog } from '../../connection/custom-color-dialog';

/** What the field is given: how it is shown, the color in the form (`''` for none), the list, and the form's name. */
export interface ColorFieldProps {
  readonly field: FieldView | undefined;
  readonly value: ConnectionColor | '';
  readonly choices: readonly ChoiceView[];
  /** The name of the connection, for the line **Color of <name>** of the dialog. */
  readonly name: string;
  readonly onChange: (value: ConnectionColor | '') => void;
}

const customValue = 'custom';

/** The entry of a color in the list: its dot, and **Custom color…** set apart. */
function optionOf(choice: ChoiceView): SelectOption {
  if (choice.value === customValue) {
    return { value: choice.value, label: choice.label, separated: true, muted: true };
  }
  const color = choice.color;
  const dot = isPresetColor(color) ? <ColorDot preset={color} /> : <ColorDot custom={color} />;
  return { value: choice.value, label: choice.label, start: dot };
}

/** The list **Color**, with the dot of each color and the dialog of **Custom color…**. */
export function ColorField({ field, value, choices, name, onChange }: ColorFieldProps): React.JSX.Element | null {
  const [choosing, setChoosing] = useState(false);
  if (field === undefined) {
    return null;
  }
  const custom = choices.find((choice) => choice.value === customValue);
  return (
    <>
      <Field label={field.label}>
        <Select
          value={value}
          options={choices.map(optionOf)}
          disabled={field.disabled}
          data-field="color"
          data-feature={field.element}
          invalid={field.marked}
          onChange={(chosen) => {
            if (chosen === customValue) {
              setChoosing(true);
              return;
            }
            onChange(colorOfText(chosen) ?? '');
          }}
        />
      </Field>
      {choosing && custom !== undefined ? (
        <CustomColorDialog
          name={name}
          start={value === '' ? 'blue' : value}
          onApply={(color) => {
            setChoosing(false);
            onChange(color);
          }}
          onCancel={() => {
            setChoosing(false);
          }}
        />
      ) : null}
    </>
  );
}
