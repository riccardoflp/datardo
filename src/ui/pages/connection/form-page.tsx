/**
 * `connection.form`: the app tab where a connection is written, as the board Form A of D90 draws it: the index of
 * its sections at the left, which marks the one in sight; the sections, which scroll between the heading and the
 * footer; the footer, in sight, with **Test connection** and its result, then **Cancel**, **Save** and **Save and
 * connect**. The page draws the form of the active tab; each form tab keeps what is typed in it
 * (`use-connection-form`). `Escape` or **Cancel** closes it without saving.
 */
import { useEffect, useRef, useState } from 'react';
import { openedOf, view } from '../../../features/connection/form';
import type { FormOpened, FormView, SectionName } from '../../../features/connection/form';
import type { TabId } from '../../../shared/ids';
import { activeTabOf } from '../../../shared/state/tabs';
import { Badge } from '../../components/badge';
import { Button } from '../../components/button';
import { useAppState } from '../../state/store';
import { AddressPart, EnginePart, OplogPart, SettingsPart, type PartProps } from './form-sections';
import { SshPart, TlsPart } from './tunnel-sections';
import { forgetClosedForms, useConnectionForm } from './use-connection-form';
import styles from './connection-pages.module.css';

function focusField(root: HTMLElement | null, name: string): void {
  root?.querySelector<HTMLElement>(`[data-field="${name}"]`)?.focus();
}

/** The footer: **Test connection** and the result of the last test, then **Cancel**, **Save** and **Save and connect**. */
function Footer(props: {
  readonly view: FormView;
  readonly test: () => void;
  readonly cancel: () => void;
  readonly save: (connect: boolean) => void;
}): React.JSX.Element {
  const { test, cancel, save, saveAndConnect } = props.view.buttons;
  const message = props.view.message;
  return (
    <div className={styles['footer']}>
      <Button data-feature={test.element} disabled={test.disabled} onClick={props.test}>
        {test.label}
      </Button>
      {message === undefined ? (
        <span className={styles['result']} data-result="none">
          {props.view.notTested}
        </span>
      ) : (
        <span
          className={styles['result']}
          data-result={message.ok ? 'ok' : 'refused'}
          role={message.ok ? 'status' : 'alert'}
        >
          {message.text}
        </span>
      )}
      <span className={styles['footer-buttons']}>
        <Button weight="plain" disabled={cancel.disabled} onClick={props.cancel}>
          {cancel.label}
        </Button>
        <Button
          data-feature={save.element}
          disabled={save.disabled}
          onClick={() => {
            props.save(false);
          }}
        >
          {save.label}
        </Button>
        <Button
          weight="primary"
          data-feature={saveAndConnect.element}
          disabled={saveAndConnect.disabled}
          onClick={() => {
            props.save(true);
          }}
        >
          {saveAndConnect.label}
        </Button>
      </span>
    </div>
  );
}

/** How far into the sections a section's top may be and still be the one in sight, in px. */
const inSightMargin = 48;

/**
 * The section in sight: the last whose top has passed the top of the sections; a section chosen in the index stays
 * marked while it is in sight, also when the sections cannot scroll it to the top.
 */
function sectionInSight(scroller: HTMLElement, chosen: SectionName | undefined): SectionName | undefined {
  const top = scroller.getBoundingClientRect().top;
  const sections = [...scroller.querySelectorAll<HTMLElement>('[data-section]')];
  const chosenOne = sections.find((section) => section.dataset['section'] === chosen);
  if (chosenOne !== undefined) {
    const box = chosenOne.getBoundingClientRect();
    if (box.bottom > top && box.top < scroller.getBoundingClientRect().bottom) {
      return chosen;
    }
  }
  const passed = sections.filter((section) => section.getBoundingClientRect().top - top <= inSightMargin);
  return (passed.at(-1) ?? sections[0])?.dataset['section'] as SectionName | undefined;
}

/** The index of the sections, at the left: a click scrolls to a section; the one in sight is marked. */
function FormIndex(props: {
  readonly index: FormView['index'];
  readonly current: SectionName | undefined;
  readonly go: (section: SectionName) => void;
}): React.JSX.Element {
  return (
    <nav className={styles['index']} aria-label={props.index.label}>
      {props.index.entries.map((entry) => (
        <Button
          key={entry.section}
          weight="plain"
          className={styles['index-entry']}
          data-index={entry.section}
          aria-current={props.current === entry.section ? 'location' : undefined}
          onClick={() => {
            props.go(entry.section);
          }}
        >
          <span>{entry.label}</span>
          {entry.on ? <span className={styles['index-dot']} data-on aria-hidden="true" /> : null}
        </Button>
      ))}
    </nav>
  );
}

function FormTab({ tab, opened }: { readonly tab: TabId; readonly opened: FormOpened }): React.JSX.Element {
  const form = useConnectionForm(tab, opened);
  const shown = view(form.state);
  const root = useRef<HTMLFormElement>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const [current, setCurrent] = useState<SectionName | undefined>('address');
  const chosen = useRef<SectionName | undefined>(undefined);
  const busy = form.state.busy !== undefined;
  useEffect(() => {
    focusField(root.current, shown.focus);
    // The focus moves when the tab opens and when a refusal marks another field.
  }, [shown.focus, form.state.result]);
  const follow = (): void => {
    const element = scroller.current;
    if (element !== null) {
      const inSight = sectionInSight(element, chosen.current);
      if (inSight !== chosen.current) {
        chosen.current = undefined;
      }
      setCurrent(inSight);
    }
  };
  const go = (section: SectionName): void => {
    const element = scroller.current?.querySelector<HTMLElement>(`[data-section="${section}"]`);
    chosen.current = section;
    setCurrent(section);
    element?.scrollIntoView({ block: 'start' });
  };
  const enter = (): void => {
    if (!busy) {
      form.save(false);
    }
  };
  const part: PartProps = {
    view: shown,
    form: form.state.form,
    set: form.change,
    enter,
    browse: form.browse,
    leaveString: form.leaveString,
    redisMode: form.redisMode,
    engine: form.engine,
  };
  return (
    <form
      ref={root}
      className={styles['form']}
      aria-label={shown.heading}
      onSubmit={(event) => {
        event.preventDefault();
      }}
      onKeyDown={(event) => {
        if (event.key === 'Escape') {
          event.preventDefault();
          form.cancel();
        }
      }}
    >
      <div className={styles['form-body']}>
        <FormIndex index={shown.index} current={current} go={go} />
        <div ref={scroller} className={styles['sections']} onScroll={follow}>
          <div className={styles['column']}>
            <h1 className={styles['heading']}>
              {shown.heading}
              {shown.engines === undefined ? <Badge>{shown.engine}</Badge> : null}
            </h1>
            <section className={styles['form-section']} data-section="address" aria-label={shown.addressTitle}>
              <h2 className={styles['section-title']}>{shown.addressTitle}</h2>
              <EnginePart {...part} />
              <div className={styles['grid']}>
                <AddressPart {...part} />
                <SettingsPart {...part} />
              </div>
            </section>
            <TlsPart {...part} />
            <SshPart {...part} />
            <OplogPart {...part} />
            {shown.noKeychain === undefined ? null : <p className={styles['warning']}>{shown.noKeychain}</p>}
          </div>
        </div>
      </div>
      <Footer view={shown} test={form.test} cancel={form.cancel} save={form.save} />
    </form>
  );
}

/** The connection form of the active tab. */
export function ConnectionFormPage(): React.JSX.Element | null {
  const state = useAppState();
  const active = activeTabOf(state.tabs);
  const opened = active === undefined ? undefined : openedOf(active.shows, state.connections);
  useEffect(() => {
    forgetClosedForms(state.tabs.tabs.map((tab) => tab.id));
  }, [state.tabs.tabs]);
  if (active === undefined || opened === undefined) {
    return null;
  }
  return <FormTab key={active.id} tab={active.id} opened={opened} />;
}
