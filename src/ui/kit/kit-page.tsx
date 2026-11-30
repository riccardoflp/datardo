/**
 * The page of the kit: its sections laid out as the board *Kit A* lays them (buttons over the whole width, then the
 * checks, the segmented controls with the badges and the tooltip, the fields, the selects and the menus). Every
 * control works; each is drawn in the states it can be in at rest, and the test hovers, presses and opens the others.
 */
import { useState } from 'react';
import { Button } from '../components/button';
import { Checkbox } from '../components/checkbox';
import { IconButton } from '../components/icon-button';
import { RadioGroup } from '../components/radio-group';
import { Switch } from '../components/switch';
import { KitRow, KitSection } from './kit-layout';
import { FieldsSection, MenusSection, SelectsSection, SignsSection } from './kit-sections';
import styles from './kit-page.module.css';

function ButtonsSection(): React.JSX.Element {
  const [pressed, setPressed] = useState(true);
  return (
    <KitSection title="Buttons — primary, secondary, plain, danger, icon" wide>
      <KitRow>
        <Button weight="primary">Find</Button>
        <Button weight="primary" disabled>
          Find
        </Button>
        <Button>Explain</Button>
        <Button disabled>Explain</Button>
        <Button weight="plain" icon="refresh">
          Refresh
        </Button>
        <Button weight="plain" disabled>
          Refresh
        </Button>
        <Button weight="danger">Delete many…</Button>
        <Button weight="danger" disabled>
          Delete many…
        </Button>
      </KitRow>
      <KitRow>
        <IconButton icon="copy" label="Copy" weight="secondary" />
        <IconButton icon="ellipsis" label="More" />
        <IconButton icon="trash" label="Delete" disabled />
        <Button
          weight="plain"
          aria-pressed={pressed}
          onClick={() => {
            setPressed(!pressed);
          }}
        >
          Builder
        </Button>
        <Button size="small">Small</Button>
        <IconButton icon="close" label="Close" size="small" />
      </KitRow>
    </KitSection>
  );
}

function ChecksSection(): React.JSX.Element {
  const [tls, setTls] = useState(true);
  const [readOnly, setReadOnly] = useState(false);
  const [engine, setEngine] = useState<'mongodb' | 'redis'>('mongodb');
  const [restore, setRestore] = useState(true);
  const [notify, setNotify] = useState(false);
  return (
    <KitSection title="Checkbox, radio, switch">
      <KitRow>
        <Checkbox label="Read-only" checked={readOnly} onChange={setReadOnly} />
        <Checkbox label="TLS / SSL" checked={tls} onChange={setTls} />
        <Checkbox label="3 of 8 columns" checked="mixed" onChange={() => undefined} />
        <Checkbox label="Disabled" checked={false} disabled />
        <Checkbox label="Disabled on" checked disabled />
      </KitRow>
      <KitRow>
        <RadioGroup
          label="Engine"
          value={engine}
          onChange={setEngine}
          choices={[
            { value: 'mongodb', label: 'MongoDB' },
            { value: 'redis', label: 'Redis' },
          ]}
        />
        <RadioGroup
          label="Disabled radios"
          value="on"
          disabled
          choices={[{ value: 'on', label: 'Disabled' }]}
          onChange={() => undefined}
        />
      </KitRow>
      <KitRow>
        <Switch label="Restore tabs at start" checked={restore} onChange={setRestore} />
        <Switch label="Notify" checked={notify} onChange={setNotify} />
        <Switch label="Disabled" checked disabled />
      </KitRow>
    </KitSection>
  );
}

/** The page of the kit. */
export function KitPage(): React.JSX.Element {
  return (
    <main className={styles['page']} aria-label="Controls of Datardo">
      <h1 className={styles['title']}>Controls of Datardo</h1>
      <div className={styles['board']}>
        <ButtonsSection />
        <ChecksSection />
        <SignsSection />
        <FieldsSection />
        <SelectsSection />
        <MenusSection />
      </div>
    </main>
  );
}
