/**
 * `home.show`: the Home page, drawn from what `src/features/home/show.ts` returns: the welcome with no saved
 * connection; otherwise the row of the filter (`home.filter`), **Jump back in** and the cards by folder
 * (`home.connections`, `home-connections.tsx`). Typing a character with the focus in the page types it in the filter.
 */
import * as DropdownMenu from '@radix-ui/react-dropdown-menu';
import { useState, type KeyboardEvent } from 'react';
import { view as homeView, type HomeButton, type WithConnections } from '../../../features/home/show';
import { featureId } from '../../../shared/ids';
import { isRunnable } from '../../query/built';
import { startFeature } from '../../shell/intent';
import { AppIcon } from '../../shell/top-bar/app-icon';
import { useAppState } from '../../state/store';
import { Connections } from './home-connections';
import { JumpBackIn } from './jump-back-in';
import styles from './home-page.module.css';
import { Button } from '../../components/button';
import { TextInput } from '../../components/field';
import { IconButton } from '../../components/icon-button';
import { menuClass } from '../../components/menu-button';

/** The filter field, which typing anywhere in the page types in. */
const filterId = 'home-filter';

/** Whether the feature a button starts is built: the import and the export of connections come with their cards. */
function isBuilt(button: HomeButton): boolean {
  return isRunnable(featureId(button.feature));
}

function start(button: HomeButton): void {
  startFeature(button.feature, { place: 'home' });
}

function Welcome(props: {
  readonly shown: Extract<ReturnType<typeof homeView>, { kind: 'welcome' }>;
}): React.JSX.Element {
  const { shown } = props;
  return (
    <div className={styles['welcome']}>
      <span className={styles['welcomeIcon']}>
        <AppIcon large />
      </span>
      <h1 className={styles['title']}>{shown.title}</h1>
      <p className={styles['muted']}>{shown.line}</p>
      <div className={styles['buttons']}>
        {[shown.add, shown.import].map((button, index) => (
          <Button
            key={button.element}
            weight={index === 0 ? 'primary' : 'secondary'}
            data-feature={button.element}
            disabled={!isBuilt(button)}
            onClick={() => {
              start(button);
            }}
          >
            {button.label}
          </Button>
        ))}
      </div>
    </div>
  );
}

/** The `…` of the filter row: the import and the export of connections. */
function MoreMenu({ more }: { readonly more: WithConnections['more'] }): React.JSX.Element {
  return (
    <DropdownMenu.Root modal={false}>
      <DropdownMenu.Trigger asChild>
        <IconButton icon="ellipsis" label={more.label} />
      </DropdownMenu.Trigger>
      <DropdownMenu.Portal>
        <DropdownMenu.Content className={menuClass('menu')} aria-label={more.label} align="end">
          {more.entries.map((entry) => (
            <DropdownMenu.Item
              key={entry.element}
              className={menuClass('item')}
              data-feature={entry.element}
              disabled={!isBuilt(entry)}
              onSelect={() => {
                start(entry);
              }}
            >
              {entry.label}
            </DropdownMenu.Item>
          ))}
        </DropdownMenu.Content>
      </DropdownMenu.Portal>
    </DropdownMenu.Root>
  );
}

function FilterRow(props: {
  readonly shown: WithConnections;
  readonly typed: string;
  readonly setTyped: (typed: string) => void;
}): React.JSX.Element {
  const { shown } = props;
  return (
    <div className={styles['filterRow']}>
      <TextInput
        id={filterId}
        type="search"
        className={styles['filter']}
        placeholder={shown.filter.placeholder}
        aria-label={shown.filter.label}
        data-feature={shown.filter.element}
        value={props.typed}
        onChange={(event) => {
          props.setTyped(event.target.value);
        }}
        onKeyDown={(event) => {
          if (event.key === 'Escape' && props.typed !== '') {
            event.preventDefault();
            props.setTyped('');
          }
        }}
      />
      {shown.filter.engines === undefined ? null : (
        <div role="radiogroup" aria-label={shown.filter.enginesLabel} className={styles['engines']}>
          {shown.filter.engines.map((engine) => (
            <button
              key={engine.engine}
              type="button"
              role="radio"
              aria-checked={engine.chosen}
              className={styles['engine']}
              data-feature={shown.filter.element}
              onClick={() => {
                startFeature('home.show', { place: 'home', args: { engine: engine.engine } });
              }}
            >
              {engine.label} <span className={styles['count']}>{engine.count}</span>
            </button>
          ))}
        </div>
      )}
      <span className={styles['grow']} />
      <Button
        weight="primary"
        data-feature={shown.add.element}
        onClick={() => {
          start(shown.add);
        }}
      >
        {shown.add.label}
      </Button>
      <MoreMenu more={shown.more} />
    </div>
  );
}

/** The Home page. */
export function HomePage(): React.JSX.Element {
  const state = useAppState();
  const [typed, setTyped] = useState('');
  const shown = homeView({ state, typed });
  if (shown.kind === 'welcome') {
    return <Welcome shown={shown} />;
  }
  const typeInFilter = (event: KeyboardEvent<HTMLDivElement>): void => {
    const inField = event.target instanceof HTMLInputElement || event.target instanceof HTMLTextAreaElement;
    if ((event.ctrlKey || event.metaKey) && !event.altKey && event.key.toLowerCase() === 'f') {
      event.preventDefault();
      document.getElementById(filterId)?.focus();
      return;
    }
    if (!inField && event.key.length === 1 && !event.ctrlKey && !event.altKey && !event.metaKey && event.key !== ' ') {
      event.preventDefault();
      setTyped(typed + event.key);
      document.getElementById(filterId)?.focus();
    }
  };
  return (
    <div className={styles['page']} onKeyDown={typeInFilter}>
      <FilterRow shown={shown} typed={typed} setTyped={setTyped} />
      <div className={styles['content']}>
        {shown.jumpBackIn === undefined ? null : <JumpBackIn part={shown.jumpBackIn} />}
        <Connections shown={shown} state={state} />
      </div>
    </div>
  );
}
