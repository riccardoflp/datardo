/**
 * The field of the kit (D90): its label always above it, its hint or its message under it, invalid in the error color
 * and read-only dashed. `Field` draws the label and the line under it and gives its control the ids that tie them
 * together; `TextInput` and `TextArea` are the boxes to type in, 28 px high, a radius of 6 px, a border at 3:1
 * (R10.10). A `Select` in a `Field` takes its ids the same way.
 */
import {
  createContext,
  use,
  useId,
  type InputHTMLAttributes,
  type ReactNode,
  type Ref,
  type TextareaHTMLAttributes,
} from 'react';
import styles from './field.module.css';

/** What a control takes from the field around it. */
export interface FieldIds {
  readonly id: string;
  /** The id of the label, for a control that a `<label for>` does not name (the list of a select). */
  readonly labelId: string;
  /** The id of the hint or the message under the field, when it has one. */
  readonly describedBy: string | undefined;
  readonly invalid: boolean;
}

const FieldContext = createContext<FieldIds | undefined>(undefined);

/** The ids of the field around a control, if it is in one. */
export function useFieldIds(): FieldIds | undefined {
  return use(FieldContext);
}

/** What a field is given. */
export interface FieldProps {
  readonly label: ReactNode;
  /** What helps to fill it, under it. */
  readonly hint?: ReactNode;
  /** What is wrong with what it holds, under it in the error color; the field is then invalid. */
  readonly message?: ReactNode;
  readonly className?: string | undefined;
  /** The control: a `TextInput`, a `TextArea`, a `Select`, or a row of them. */
  readonly children: ReactNode;
}

/** A label above a control, and its hint or message under it. */
export function Field({ label, hint, message, className, children }: FieldProps): React.JSX.Element {
  const id = useId();
  const note = message ?? hint;
  const noteId = note === undefined || note === null ? undefined : `${id}-note`;
  const invalid = message !== undefined && message !== null;
  const ids: FieldIds = { id, labelId: `${id}-label`, describedBy: noteId, invalid };
  return (
    <div className={[styles['field'], className].filter(Boolean).join(' ')}>
      <label id={ids.labelId} htmlFor={id} className={styles['label']}>
        {label}
      </label>
      <FieldContext value={ids}>{children}</FieldContext>
      {noteId === undefined ? null : (
        <p
          id={noteId}
          className={ids.invalid ? styles['message'] : styles['hint']}
          role={ids.invalid ? 'alert' : undefined}
        >
          {note}
        </p>
      )}
    </div>
  );
}

/** How a box to type in shows its text: in the face of the interface, or in mono for code and values. */
export type FieldFace = 'text' | 'code';

/** The attributes a box takes from its field, unless it says them itself. */
function fieldAttributes(
  ids: FieldIds | undefined,
  own: {
    readonly id?: string | undefined;
    readonly invalid?: boolean | undefined;
    readonly described?: string | undefined;
  },
): { id?: string; 'aria-describedby'?: string; 'aria-invalid'?: true } {
  const invalid = own.invalid ?? ids?.invalid ?? false;
  const id = own.id ?? ids?.id;
  const described = own.described ?? ids?.describedBy;
  return {
    ...(id === undefined ? {} : { id }),
    ...(described === undefined ? {} : { 'aria-describedby': described }),
    ...(invalid ? { 'aria-invalid': true as const } : {}),
  };
}

/** How high a box is: the kit's 28 px, or 22 px in a dense row (a line of a list, a rule of the formatting). */
export type FieldSize = 'normal' | 'small';

/** What a box of one line is given: what an `<input>` takes, and whether it is invalid. */
export interface TextInputProps extends Omit<InputHTMLAttributes<HTMLInputElement>, 'size'> {
  readonly invalid?: boolean;
  readonly face?: FieldFace;
  readonly size?: FieldSize;
  readonly ref?: Ref<HTMLInputElement>;
}

/** A box of one line to type in: text, a number, a password, a search. */
export function TextInput({
  invalid,
  face = 'text',
  size = 'normal',
  className,
  type = 'text',
  ...rest
}: TextInputProps): React.JSX.Element {
  const ids = useFieldIds();
  const own = { id: rest.id, invalid, described: rest['aria-describedby'] };
  return (
    <input
      {...rest}
      {...fieldAttributes(ids, own)}
      type={type}
      className={[
        styles['input'],
        face === 'code' ? styles['code'] : undefined,
        size === 'small' ? styles['small'] : undefined,
        className,
      ]
        .filter(Boolean)
        .join(' ')}
    />
  );
}

/** What a box of several lines is given. */
export interface TextAreaProps extends TextareaHTMLAttributes<HTMLTextAreaElement> {
  readonly invalid?: boolean;
  readonly face?: FieldFace;
  readonly ref?: Ref<HTMLTextAreaElement>;
}

/** A box of several lines to type in. */
export function TextArea({ invalid, face = 'text', className, ...rest }: TextAreaProps): React.JSX.Element {
  const ids = useFieldIds();
  const own = { id: rest.id, invalid, described: rest['aria-describedby'] };
  return (
    <textarea
      {...rest}
      {...fieldAttributes(ids, own)}
      className={[styles['area'], face === 'code' ? styles['code'] : undefined, className].filter(Boolean).join(' ')}
    />
  );
}
