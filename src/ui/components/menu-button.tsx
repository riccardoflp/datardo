/**
 * The menu button of the kit (D90) and the look of every menu: a button (or an icon button) that opens a menu under
 * it, Radix's dropdown menu (D3) for the keys and the focus, drawn as the kit draws a select's list: raised, its
 * entries 28 px high, the one in view on the hovered color, a checked entry ticked. `menuClass` gives the same look to
 * a context menu or a menu opened at a point.
 */
import * as DropdownMenu from '@radix-ui/react-dropdown-menu';
import type { ReactNode, Ref } from 'react';
import { Button, type ButtonWeight } from './button';
import { TickMark } from './marks';
import styles from './menu.module.css';

/** The parts of a menu. */
export type MenuPart = 'menu' | 'item' | 'separator' | 'label' | 'mark' | 'shortcut' | 'danger';

/** The class of a part of a menu, for a menu of Radix drawn by a page (a context menu, a submenu). */
export function menuClass(part: MenuPart): string {
  return styles[part] ?? '';
}

/** What a menu button is given. */
export interface MenuButtonProps {
  /** The button's text, or its accessible name when it shows an icon only. */
  readonly label: string;
  readonly icon?: string;
  /** Only the icon shows; the label is its name and its tooltip. */
  readonly iconOnly?: boolean;
  readonly weight?: ButtonWeight;
  readonly disabled?: boolean;
  /** The identifier of the button's element, written whole by the caller (`data-feature`). */
  readonly element?: string;
  /** The menu's accessible name, when it is not the label. */
  readonly menuLabel?: string;
  readonly align?: 'start' | 'end';
  /** The entries: `MenuItem`, `MenuCheckItem` and `MenuSeparator`. */
  readonly children: ReactNode;
  readonly ref?: Ref<HTMLButtonElement>;
}

/** A button that opens a menu. */
export function MenuButton({ ref, ...props }: MenuButtonProps): React.JSX.Element {
  const iconOnly = props.iconOnly === true;
  return (
    <DropdownMenu.Root modal={false}>
      <DropdownMenu.Trigger asChild disabled={props.disabled}>
        <Button
          {...(ref === undefined ? {} : { ref })}
          weight={props.weight ?? 'secondary'}
          {...(props.icon === undefined ? {} : { icon: props.icon })}
          className={iconOnly ? styles['icon-only'] : undefined}
          aria-label={iconOnly ? props.label : undefined}
          title={iconOnly ? props.label : undefined}
          data-feature={props.element}
        >
          {iconOnly ? null : props.label}
          {iconOnly ? null : (
            <span className={`codicon codicon-chevron-down ${styles['chevron'] ?? ''}`} aria-hidden="true" />
          )}
        </Button>
      </DropdownMenu.Trigger>
      <DropdownMenu.Portal>
        <DropdownMenu.Content
          className={styles['menu']}
          align={props.align ?? 'start'}
          sideOffset={4}
          aria-label={props.menuLabel ?? props.label}
        >
          {props.children}
        </DropdownMenu.Content>
      </DropdownMenu.Portal>
    </DropdownMenu.Root>
  );
}

/** What an entry of a menu is given. */
export interface MenuItemProps {
  readonly children: ReactNode;
  readonly onSelect: () => void;
  readonly disabled?: boolean;
  /** In the error color: an entry that removes or changes much. */
  readonly danger?: boolean;
  /** The keys that do the same, at the right. */
  readonly shortcut?: string;
  readonly element?: string;
  readonly title?: string;
}

/** An entry of a menu. */
export function MenuItem(props: MenuItemProps): React.JSX.Element {
  return (
    <DropdownMenu.Item
      className={[styles['item'], props.danger === true ? styles['danger'] : undefined].filter(Boolean).join(' ')}
      disabled={props.disabled === true}
      data-feature={props.element}
      title={props.title}
      onSelect={props.onSelect}
    >
      <span className={styles['label']}>{props.children}</span>
      {props.shortcut === undefined ? null : <kbd className={styles['shortcut']}>{props.shortcut}</kbd>}
    </DropdownMenu.Item>
  );
}

/** An entry of a menu that is on or off, ticked when on. */
export function MenuCheckItem(props: Omit<MenuItemProps, 'danger'> & { readonly checked: boolean }): React.JSX.Element {
  return (
    <DropdownMenu.CheckboxItem
      className={styles['item']}
      checked={props.checked}
      disabled={props.disabled === true}
      data-feature={props.element}
      title={props.title}
      onSelect={props.onSelect}
    >
      <span className={styles['label']}>{props.children}</span>
      <DropdownMenu.ItemIndicator className={styles['mark']}>
        <TickMark />
      </DropdownMenu.ItemIndicator>
    </DropdownMenu.CheckboxItem>
  );
}

/** A line between groups of entries. */
export function MenuSeparator(): React.JSX.Element {
  return <DropdownMenu.Separator className={styles['separator']} />;
}
