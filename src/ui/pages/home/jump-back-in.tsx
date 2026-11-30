/**
 * `home.jump-back-in` and `home.forget-recent`: the things used last, drawn from what
 * `src/features/home/jump-back-in.ts` returns, as the board Home A of D90 draws them: one row that wraps, the heading,
 * a chip for each place (the dot of its connection, the icon of its kind, its title; its whole path as its tooltip),
 * then **Clear**. A chip opens what it names (`palette.open-result`); **Clear** and **Remove from Jump back in** in a
 * chip's menu forget recent places. `Left` and `Right` move between the chips.
 */
import * as ContextMenu from '@radix-ui/react-context-menu';
import type { JumpBackIn as JumpBackInView, JumpItem } from '../../../features/home/jump-back-in';
import { openArgs } from '../../../features/palette/open-result';
import { startFeature } from '../../shell/intent';
import styles from './jump-back-in.module.css';
import { colorAttributes } from '../../components/color';
import { Button } from '../../components/button';
import { menuClass } from '../../components/menu-button';

function forget(args: { readonly key: string } | { readonly all: true }): void {
  startFeature('home.forget-recent', { place: 'home', args });
}

function Item(props: { readonly item: JumpItem; readonly part: JumpBackInView }): React.JSX.Element {
  const { item, part } = props;
  return (
    <ContextMenu.Root modal={false}>
      <ContextMenu.Trigger asChild>
        <li>
          <button
            type="button"
            className={styles['chip']}
            data-feature={item.file === undefined ? 'home.jump-back-in@home' : item.file.element}
            aria-label={item.spoken}
            title={item.tooltip}
            {...colorAttributes(item.color)}
            onClick={() => {
              if (item.file === undefined) {
                startFeature('palette.open-result', { place: 'home', args: openArgs(item.opens, 'foreground') });
              } else {
                startFeature('playground.open-file', { place: 'home', args: { path: item.file.path } });
              }
            }}
          >
            <span className={styles['dot']} data-dot aria-hidden="true" />
            <span className={`codicon codicon-${item.icon} ${styles['icon'] ?? ''}`} aria-hidden="true" />
            <span className={styles['title']}>{item.title}</span>
          </button>
        </li>
      </ContextMenu.Trigger>
      <ContextMenu.Portal>
        <ContextMenu.Content className={menuClass('menu')} aria-label={item.menuLabel}>
          <ContextMenu.Item
            className={menuClass('item')}
            data-feature={part.remove.element}
            onSelect={() => {
              forget({ key: item.key });
            }}
          >
            {part.remove.label}
          </ContextMenu.Item>
        </ContextMenu.Content>
      </ContextMenu.Portal>
    </ContextMenu.Root>
  );
}

/** `Left` and `Right` move the focus to the chip before or after. */
function moveBetweenChips(event: React.KeyboardEvent<HTMLUListElement>): void {
  const step = event.key === 'ArrowRight' ? 1 : event.key === 'ArrowLeft' ? -1 : 0;
  if (step === 0) {
    return;
  }
  const chips = [...event.currentTarget.querySelectorAll<HTMLButtonElement>('button')];
  const next = chips[chips.findIndex((chip) => chip === document.activeElement) + step];
  if (next !== undefined) {
    event.preventDefault();
    next.focus();
  }
}

/** **Jump back in**: one row of chips between its heading and **Clear**. */
export function JumpBackIn({ part }: { readonly part: JumpBackInView }): React.JSX.Element {
  return (
    <section className={styles['row']} aria-labelledby="home-jump-back-in">
      <h2 id="home-jump-back-in" className={styles['heading']}>
        {part.heading}
      </h2>
      <ul className={styles['chips']} onKeyDown={moveBetweenChips}>
        {part.items.map((item) => (
          <Item key={item.key} item={item} part={part} />
        ))}
      </ul>
      <Button
        weight="plain"
        size="small"
        data-feature={part.clear.element}
        onClick={() => {
          forget({ all: true });
        }}
      >
        {part.clear.label}
      </Button>
    </section>
  );
}
