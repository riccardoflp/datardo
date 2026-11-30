/**
 * The buttons of the query bar (`query.bar`), each with its Codicon before its name: the run button and **Reset**, the
 * toggle of the query's place (`query.position`), **Builder**, **Queries**, **Explain**, **Code**, and the `⋯` button
 * whose menu holds **Update many…** and **Delete many…**. In a section that runs something else from the bar (the
 * Schema section's **Analyze**, the Chart section's **Draw**), the run button starts that instead ({@link RunInstead}).
 */
import { IconButton } from '../components/icon-button';
import { Button, buttonClass, type ButtonWeight } from '../components/button';
import { MenuButton, MenuItem } from '../components/menu-button';
import type { BarButton } from '../../features/query/bar';
import type { Target } from '../../shared/target';
import { showCode } from '../pages/code/code-actions';
import { startOnFilter } from '../pages/document/document-actions';
import { QueriesButton } from '../pages/saved-query/queries-list';
import { startFeature } from '../shell/intent';
import { text } from '../../features/query/text';
import { pressRun, resetBar, toggleBuilder, toggleOptions } from './bar-actions';
import { isBuilt } from './built';
import type { CollectionRef } from './collection-reads';
import { spokenName } from './spoken-name';

/**
 * What the run button does in a section that runs something else from the bar: its label, its element, its run; and,
 * while what it started runs, **Cancel** in its place, which stops it (`runner.cancel`).
 */
export interface RunInstead {
  readonly label: string;
  readonly element: string;
  readonly run: () => void;
  /** What it started is running: the bar reads **Cancel** 400 ms after it started. */
  readonly running?: boolean;
  /** Stops what it started. */
  readonly cancel?: () => void;
}

/** The collection of the tab, as the target of the features the bar starts. */
function targetOf(ref: CollectionRef): Target {
  return { kind: 'collection', connection: ref.connection, database: ref.database, collection: ref.collection };
}

function pressed(ref: CollectionRef, button: BarButton): void {
  switch (button.element) {
    case 'query.builder@query-bar':
      toggleBuilder(ref);
      return;
    case 'query.find-options@query-bar':
      toggleOptions(ref);
      return;
    case 'query.reset@query-bar':
      resetBar(ref);
      return;
    case 'query.run@query-bar':
    case 'runner.cancel@list':
      pressRun(ref);
      return;
    case 'query.position@query-bar':
      // The toggle moves the query of every collection tab; nothing runs.
      startFeature('query.position', {
        place: 'query-bar',
        target: targetOf(ref),
        args: { position: button.pressed === true ? 'top' : 'right' },
      });
      return;
    case 'explain.show@query-bar':
      startFeature('explain.show', { place: 'query-bar', target: targetOf(ref) });
      return;
    case 'codegen.show@query-bar':
      showCode(ref, { kind: 'query' }, 'query-bar');
      return;
    case 'document.update-many@query-bar':
    case 'document.delete-many@query-bar':
      void startOnFilter(ref, button.element);
      return;
    default:
      return;
  }
}

/** How much a button of the bar weighs: the run button is the view's primary one, the others plain (D90). */
function weightOf(run: boolean): ButtonWeight {
  return run ? 'primary' : 'plain';
}

/** One button of the bar. */
export function BarButtonView({
  button,
  collectionRef,
  instead,
}: {
  readonly button: BarButton;
  readonly collectionRef: CollectionRef;
  readonly instead?: RunInstead | undefined;
}): React.JSX.Element {
  const run = button.element === 'query.run@query-bar' || button.element === 'runner.cancel@list';
  const icon = button.icon === undefined ? {} : { icon: button.icon };
  if (run && instead?.running === true && instead.cancel !== undefined) {
    return (
      <Button
        weight="primary"
        icon="debug-stop"
        data-feature="runner.cancel@list"
        title={text.bar.cancelTip}
        onClick={instead.cancel}
      >
        <span>{text.bar.cancel}</span>
      </Button>
    );
  }
  if (run && instead !== undefined) {
    return (
      <Button weight="primary" {...icon} data-feature={instead.element} onClick={instead.run}>
        <span>{instead.label}</span>
      </Button>
    );
  }
  if (button.element === 'saved-query.show@query-bar') {
    return (
      <QueriesButton
        collectionRef={collectionRef}
        label={button.label}
        spoken={spokenName(button.name, button.label)}
        {...(button.tip === undefined ? {} : { tip: button.tip })}
        {...(button.icon === undefined ? {} : { icon: button.icon })}
        className={buttonClass('plain')}
      />
    );
  }
  if (button.label === '' && button.icon !== undefined) {
    return (
      <IconButton
        weight="plain"
        icon={button.icon}
        label={button.name}
        {...(button.tip === undefined ? {} : { tooltip: button.tip })}
        title={button.tip}
        data-feature={button.element}
        aria-pressed={button.pressed}
        onClick={() => {
          pressed(collectionRef, button);
        }}
      />
    );
  }
  return (
    <Button
      weight={weightOf(run)}
      {...icon}
      data-feature={button.element}
      aria-label={button.label === '' ? button.name : spokenName(button.name, button.label)}
      title={button.tip}
      aria-pressed={button.pressed}
      onClick={() => {
        pressed(collectionRef, button);
      }}
    >
      {button.label === '' ? null : <span>{button.label}</span>}
    </Button>
  );
}

/** Some buttons of the bar, those whose feature is built, in a group of the bar's layout. */
export function BarButtons({
  buttons,
  className,
  collectionRef,
  instead,
}: {
  readonly buttons: readonly BarButton[];
  readonly className: string;
  readonly collectionRef: CollectionRef;
  readonly instead?: RunInstead | undefined;
}): React.JSX.Element | null {
  const shown = buttons.filter((button) => isBuilt(button.element));
  if (shown.length === 0) {
    return null;
  }
  return (
    <div className={className}>
      {shown.map((button) => (
        <BarButtonView key={button.element} button={button} collectionRef={collectionRef} instead={instead} />
      ))}
    </div>
  );
}

/** The `⋯` button at the right end of the tools, whose menu holds **Update many…** and **Delete many…**. */
export function MoreButton({
  more,
  writes,
  collectionRef,
}: {
  readonly more: { readonly label: string; readonly tip: string };
  readonly writes: readonly BarButton[];
  readonly collectionRef: CollectionRef;
}): React.JSX.Element | null {
  const shown = writes.filter((button) => isBuilt(button.element));
  if (shown.length === 0) {
    return null;
  }
  return (
    <MenuButton label={more.label} icon="ellipsis" iconOnly weight="plain" align="end">
      {shown.map((button) => (
        <MenuItem
          key={button.element}
          element={button.element}
          {...(button.tip === undefined ? {} : { title: button.tip })}
          danger={button.element === 'document.delete-many@query-bar'}
          onSelect={() => {
            pressed(collectionRef, button);
          }}
        >
          {button.icon === undefined ? null : <span className={`codicon codicon-${button.icon}`} aria-hidden="true" />}
          {button.label}
        </MenuItem>
      ))}
    </MenuButton>
  );
}
