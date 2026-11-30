/**
 * `connection.menu`: the menu of a saved connection, drawn from the entries its View gives, as a `…` button
 * (`ConnectionMenuButton`) or as the context menu of the element it wraps (`ConnectionContextMenu`): a right click,
 * `Shift+F10` or the menu key. An entry starts its feature on the connection, from the place of the menu.
 */
import * as ContextMenu from '@radix-ui/react-context-menu';
import * as DropdownMenu from '@radix-ui/react-dropdown-menu';
import { useRef } from 'react';
import { view, type MenuEntry, type MenuPlace } from '../../features/connection/menu';
import { view as cardMenu } from '../../features/home/card-menu';
import type { ConnectionId } from '../../shared/ids';
import { connectionClipboardOf } from '../../features/connection/parts/clipboard';
import type { AppState } from '../../shared/state';
import { savedConnection } from '../../shared/state/connections';
import { startFeature } from '../shell/intent';
import { useAppState } from '../state/store';
import { IconButton } from '../components/icon-button';
import { menuClass } from '../components/menu-button';

function start(entry: Extract<MenuEntry, { kind: 'item' }>, props: ConnectionMenuProps): void {
  startFeature(entry.feature, {
    place: props.place,
    target: { kind: 'connection', connection: props.connection },
    ...(entry.args === undefined ? {} : { args: entry.args }),
  });
  props.onChosen?.();
}

function menuOf(state: AppState, connection: ConnectionId, place: MenuPlace): ReturnType<typeof view> | undefined {
  const { connections } = state;
  const saved = savedConnection(connections, connection);
  if (saved === undefined) {
    return undefined;
  }
  const clipboard = connectionClipboardOf(state.runner);
  // On Home, the menu of a card (`home.card-menu`): the same entries, opened from the card.
  return place === 'home'
    ? cardMenu({ connections, connection: saved, clipboard })
    : view({ connections, connection: saved, place, clipboard });
}

/** What both menus are given: the connection, and where the menu is drawn. */
export interface ConnectionMenuProps {
  readonly connection: ConnectionId;
  readonly place: MenuPlace;
  /** Called after an entry is chosen: the connection switcher closes. */
  readonly onChosen?: () => void;
}

/** The `…` button of a connection, which opens its menu. */
export function ConnectionMenuButton(
  props: ConnectionMenuProps & { readonly className?: string | undefined },
): React.JSX.Element | null {
  const menu = menuOf(useAppState(), props.connection, props.place);
  // An entry chosen leaves the focus where its feature puts it (a form, a dialog), not on the trigger.
  const chosen = useRef(false);
  const keepFocus = (event: Event): void => {
    if (chosen.current) {
      event.preventDefault();
      chosen.current = false;
    }
  };
  if (menu === undefined) {
    return null;
  }
  return (
    <DropdownMenu.Root modal={false}>
      <DropdownMenu.Trigger asChild>
        <IconButton
          icon="ellipsis"
          label={menu.label}
          size="small"
          {...(props.className === undefined ? {} : { className: props.className })}
          data-feature={menu.element}
        />
      </DropdownMenu.Trigger>
      <DropdownMenu.Portal>
        <DropdownMenu.Content
          className={menuClass('menu')}
          aria-label={menu.label}
          align="end"
          onCloseAutoFocus={keepFocus}
        >
          {menu.entries.map((entry, index) =>
            entry.kind === 'separator' ? (
              <DropdownMenu.Separator key={`separator ${String(index)}`} className={menuClass('separator')} />
            ) : (
              <DropdownMenu.Item
                key={entry.element}
                className={menuClass('item')}
                data-feature={entry.element}
                onSelect={() => {
                  chosen.current = true;
                  start(entry, props);
                }}
              >
                {entry.label}
              </DropdownMenu.Item>
            ),
          )}
        </DropdownMenu.Content>
      </DropdownMenu.Portal>
    </DropdownMenu.Root>
  );
}

/** Wraps the element of a connection with its context menu. */
export function ConnectionContextMenu(
  props: ConnectionMenuProps & { readonly children: React.JSX.Element },
): React.JSX.Element {
  const menu = menuOf(useAppState(), props.connection, props.place);
  // An entry chosen leaves the focus where its feature puts it (a form, a dialog), not on the trigger.
  const chosen = useRef(false);
  const keepFocus = (event: Event): void => {
    if (chosen.current) {
      event.preventDefault();
      chosen.current = false;
    }
  };
  if (menu === undefined) {
    return props.children;
  }
  return (
    <ContextMenu.Root modal={false}>
      <ContextMenu.Trigger asChild>{props.children}</ContextMenu.Trigger>
      <ContextMenu.Portal>
        <ContextMenu.Content
          className={menuClass('menu')}
          aria-label={menu.label}
          data-feature={menu.element}
          onCloseAutoFocus={keepFocus}
        >
          {menu.entries.map((entry, index) =>
            entry.kind === 'separator' ? (
              <ContextMenu.Separator key={`separator ${String(index)}`} className={menuClass('separator')} />
            ) : (
              <ContextMenu.Item
                key={entry.element}
                className={menuClass('item')}
                data-feature={entry.element}
                onSelect={() => {
                  chosen.current = true;
                  start(entry, props);
                }}
              >
                {entry.label}
              </ContextMenu.Item>
            ),
          )}
        </ContextMenu.Content>
      </ContextMenu.Portal>
    </ContextMenu.Root>
  );
}
