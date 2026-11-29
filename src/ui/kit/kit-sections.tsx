/**
 * The sections of the page of the kit that show the segmented controls, the badges, the tooltip, the fields, the
 * selects and the menus.
 */
import { useState } from 'react';
import { Badge } from '../components/badge';
import { Button } from '../components/button';
import { ColorDot } from '../components/color-dot';
import { Field, TextArea, TextInput } from '../components/field';
import { IconButton } from '../components/icon-button';
import { MenuButton, MenuCheckItem, MenuItem, MenuSeparator } from '../components/menu-button';
import { Segmented } from '../components/segmented';
import { Select, type SelectOption } from '../components/select';
import { StillTooltip } from '../components/tooltip';
import { KitRow, KitSection } from './kit-layout';
import styles from './kit-page.module.css';

const colors: readonly SelectOption[] = [
  { value: '', label: 'None', start: <ColorDot /> },
  { value: 'red', label: 'Red', start: <ColorDot preset="red" /> },
  { value: 'green', label: 'Green', start: <ColorDot preset="green" /> },
  { value: 'blue', label: 'Blue', start: <ColorDot preset="blue" /> },
  { value: 'custom', label: 'Custom color…', separated: true, muted: true },
];

const sizes: readonly SelectOption[] = ['10', '20', '50', '100', '200', '500'].map((size) => ({
  value: size,
  label: size,
}));

/** The segmented controls, the badges and the tooltip. */
export function SignsSection(): React.JSX.Element {
  const [mode, setMode] = useState('find');
  const [view, setView] = useState('json');
  return (
    <KitSection title="Segmented, badges, tooltip">
      <KitRow>
        <Segmented
          label="Mode"
          value={mode}
          onChange={setMode}
          choices={[
            { value: 'find', label: 'Find' },
            { value: 'aggregate', label: 'Aggregate' },
          ]}
        />
        <Segmented
          label="View"
          value={view}
          onChange={setView}
          choices={[
            { value: 'table', label: 'Table' },
            { value: 'json', label: 'JSON' },
            { value: 'tree', label: 'Tree' },
          ]}
        />
      </KitRow>
      <KitRow>
        <Badge tone="warning">read-only</Badge>
        <Badge>120</Badge>
        <Badge tone="accent">connected</Badge>
        <Badge tone="danger">failed</Badge>
        <Badge tone="outline">not applied</Badge>
      </KitRow>
      <KitRow>
        <IconButton
          icon="graph-line"
          label="Explain"
          weight="secondary"
          tooltip="Explain the query"
          shortcut="Ctrl+E"
        />
        <StillTooltip content="Explain the query" shortcut="Ctrl+E" />
      </KitRow>
    </KitSection>
  );
}

/** The fields: with a placeholder, in mono, invalid with its message, read-only, disabled, of several lines. */
export function FieldsSection(): React.JSX.Element {
  const [name, setName] = useState('');
  const [address, setAddress] = useState('mongodb://localhost:27017');
  const [port, setPort] = useState('70000');
  return (
    <KitSection title="Fields — label always above">
      <div className={styles['grid']}>
        <Field label="Name" hint="Shown on Home.">
          <TextInput
            value={name}
            placeholder="Shown on Home (default: the host)"
            onChange={(event) => {
              setName(event.target.value);
            }}
          />
        </Field>
        <Field label="Connection string">
          <TextInput
            face="code"
            value={address}
            onChange={(event) => {
              setAddress(event.target.value);
            }}
          />
        </Field>
        <Field label="Port" message="A port is 1 to 65535.">
          <TextInput
            face="code"
            value={port}
            onChange={(event) => {
              setPort(event.target.value);
            }}
          />
        </Field>
        <Field label="Database (read-only)">
          <TextInput face="code" value="shop" readOnly />
        </Field>
        <Field label="Disabled">
          <TextInput value="localhost" disabled />
        </Field>
        <Field label="Note">
          <TextArea rows={2} defaultValue="Several lines." />
        </Field>
      </div>
    </KitSection>
  );
}

/** The selects: with the dots of colors and an entry set apart, in mono, invalid, with a placeholder, disabled. */
export function SelectsSection(): React.JSX.Element {
  const [color, setColor] = useState('green');
  const [size, setSize] = useState('50');
  const [unit, setUnit] = useState<string | undefined>(undefined);
  return (
    <KitSection title="Select — drawn by Datardo, never the system's">
      <div className={styles['grid']}>
        <Field label="Color">
          <Select value={color} options={colors} onChange={setColor} />
        </Field>
        <Field label="Page size">
          <Select face="code" value={size} options={sizes} onChange={setSize} />
        </Field>
        <Field label="Unit" message="Choose a unit.">
          <Select
            value={unit}
            placeholder="Choose…"
            options={[
              { value: 'hours', label: 'Hours' },
              { value: 'days', label: 'Days' },
            ]}
            onChange={setUnit}
          />
        </Field>
        <Field label="Disabled">
          <Select value="green" options={colors} disabled onChange={setColor} />
        </Field>
      </div>
    </KitSection>
  );
}

/** The menu buttons. */
export function MenusSection(): React.JSX.Element {
  const [wrap, setWrap] = useState(true);
  return (
    <KitSection title="Menu button">
      <KitRow>
        <MenuButton label="Export">
          <MenuItem onSelect={() => undefined} shortcut="Ctrl+S">
            Export to a file…
          </MenuItem>
          <MenuItem onSelect={() => undefined}>Copy as JSON</MenuItem>
          <MenuCheckItem
            checked={wrap}
            onSelect={() => {
              setWrap(!wrap);
            }}
          >
            Wrap lines
          </MenuCheckItem>
          <MenuSeparator />
          <MenuItem onSelect={() => undefined} danger>
            Drop collection…
          </MenuItem>
        </MenuButton>
        <MenuButton label="More" icon="ellipsis" iconOnly weight="plain">
          <MenuItem onSelect={() => undefined}>Refresh</MenuItem>
          <MenuItem onSelect={() => undefined} disabled>
            Rename…
          </MenuItem>
        </MenuButton>
        <Button weight="plain" disabled>
          Nothing to do
        </Button>
      </KitRow>
    </KitSection>
  );
}
