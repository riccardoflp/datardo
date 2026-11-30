/**
 * **Hint** of the row that **Options** opens (`query.find-options`): a field of one line, in the code face, which
 * suggests the names of the indexes of the collection in the kit's list as the user types (none on a view). While the
 * list is open, the arrows move in it and `Enter` or `Tab` writes the name in view; `Esc` closes it. Otherwise `Enter`
 * and `Ctrl+Enter` run the query.
 */
import { useEffect, useId, useState } from 'react';
import type { BarField } from '../../features/query/bar';
import { TextInput } from '../components/field';
import { SelectList, entryId } from '../components/select-list';
import { editField } from './bar-actions';
import { readIndexNames, type CollectionRef } from './collection-reads';
import type { CollectionTab } from './collection-store';

/** The names offered for a text: those that contain it, the ones that start with it first; none equal to it. */
export function offeredNames(names: readonly string[], written: string): readonly string[] {
  const typed = written.trim().toLowerCase();
  const matching = names.filter((name) => name.toLowerCase().includes(typed) && name !== written.trim());
  return [
    ...matching.filter((name) => name.toLowerCase().startsWith(typed)),
    ...matching.filter((name) => !name.toLowerCase().startsWith(typed)),
  ];
}

/** **Hint**, with the names of the indexes as suggestions. */
export function HintField({
  field,
  collectionRef,
  collection,
  onRun,
}: {
  readonly field: BarField;
  readonly collectionRef: CollectionRef;
  readonly collection: CollectionTab;
  readonly onRun: () => void;
}): React.JSX.Element {
  const listId = useId();
  const [input, setInput] = useState<HTMLInputElement | null>(null);
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(0);
  useEffect(() => {
    void readIndexNames(collectionRef);
  }, [collectionRef]);
  const names = collection.indexNames.kind === 'read' ? collection.indexNames.names : [];
  const offered = offeredNames(names, field.text);
  const shown = open && offered.length > 0 && input !== null;
  const write = (index: number): void => {
    const name = offered[index];
    if (name !== undefined) {
      editField(collectionRef, 'hint', name);
    }
    setOpen(false);
  };
  return (
    <>
      <TextInput
        ref={setInput}
        face="code"
        type="text"
        role="combobox"
        aria-label={field.label}
        aria-autocomplete="list"
        aria-expanded={shown}
        aria-controls={shown ? listId : undefined}
        aria-activedescendant={shown ? entryId(listId, active) : undefined}
        aria-invalid={field.invalid ? true : undefined}
        autoComplete="off"
        spellCheck={false}
        placeholder={field.placeholder}
        value={field.text}
        data-field={field.field}
        onFocus={() => {
          setOpen(true);
          setActive(0);
        }}
        onBlur={() => {
          setOpen(false);
        }}
        onChange={(event) => {
          editField(collectionRef, 'hint', event.target.value);
          setOpen(true);
          setActive(0);
        }}
        onKeyDown={(event) => {
          if (shown && (event.key === 'ArrowDown' || event.key === 'ArrowUp')) {
            event.preventDefault();
            const step = event.key === 'ArrowDown' ? 1 : -1;
            setActive((offered.length + active + step) % offered.length);
            return;
          }
          if (shown && (event.key === 'Enter' || event.key === 'Tab') && !event.ctrlKey && !event.metaKey) {
            event.preventDefault();
            write(active);
            return;
          }
          if (shown && event.key === 'Escape') {
            event.preventDefault();
            event.stopPropagation();
            setOpen(false);
            return;
          }
          if (event.key === 'Enter') {
            event.preventDefault();
            setOpen(false);
            onRun();
          }
        }}
      />
      {shown ? (
        <SelectList
          id={listId}
          trigger={input}
          entries={offered.map((name) => ({ label: name, value: name, disabled: false }))}
          chosen={-1}
          active={active}
          code
          labelledBy={undefined}
          label={field.label}
          onHover={setActive}
          onChoose={write}
        />
      ) : null}
    </>
  );
}
