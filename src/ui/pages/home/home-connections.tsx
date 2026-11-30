/**
 * `home.connections`: the cards of Home by folder, drawn from what `src/features/home/connections.ts` returns. With the
 * focus on a card, the arrow keys move between the cards, across the groups; `Ctrl+X`, `Ctrl+C` and `Ctrl+V` cut,
 * copy and paste its connection (`connection.cut`, `connection.copy`, `connection.paste`), `Ctrl+V` on a folder's
 * heading pastes on that folder, and elsewhere in **Connections** in the copied connection's own folder. A card is
 * dragged onto a folder, onto another card or out of its folder (`home.drag-card`); the group it would join is marked
 * while it is dragged.
 */
import { useRef, useState, type DragEvent, type KeyboardEvent } from 'react';
import type { CardGroup } from '../../../features/home/connections';
import type { WithConnections } from '../../../features/home/show';
import type { ConnectionId } from '../../../shared/ids';
import type { AppState } from '../../../shared/state';
import { FolderMenuButton } from '../../connection/folder-menu';
import { startFeature } from '../../shell/intent';
import { HomeCard } from './home-card';
import styles from './home-page.module.css';
import { pointerInside } from '../../components/pointer-inside';

/** The card the arrow keys move the focus to, across the groups. */
function moveBetweenCards(event: KeyboardEvent<HTMLElement>): void {
  const from = event.target instanceof HTMLElement ? event.target : null;
  if (from?.dataset['card'] === undefined) {
    return;
  }
  const cards = [...event.currentTarget.querySelectorAll<HTMLElement>('[data-card]')];
  const index = cards.indexOf(from);
  const columns = getComputedStyle(from.parentElement ?? from).gridTemplateColumns.split(' ').length;
  const steps: Readonly<Record<string, number>> = {
    ArrowRight: 1,
    ArrowLeft: -1,
    ArrowDown: columns,
    ArrowUp: -columns,
  };
  const step = steps[event.key];
  const to = step === undefined ? undefined : cards[Math.min(cards.length - 1, Math.max(0, index + step))];
  if (to !== undefined) {
    event.preventDefault();
    to.focus();
  }
}

const clipboardKeys: Readonly<Record<string, 'connection.cut' | 'connection.copy' | 'connection.paste'>> = {
  x: 'connection.cut',
  c: 'connection.copy',
  v: 'connection.paste',
};

/**
 * `Ctrl+X`, `Ctrl+C` and `Ctrl+V` in **Connections**: on a card, its connection; `Ctrl+V` on a folder's heading pastes
 * on that folder, elsewhere in the copied connection's own folder.
 */
function clipboardKey(event: KeyboardEvent<HTMLElement>): void {
  const withCtrl = (event.ctrlKey || event.metaKey) && !event.altKey && !event.shiftKey;
  const feature = withCtrl ? clipboardKeys[event.key.toLowerCase()] : undefined;
  const at = event.target instanceof Element ? event.target : null;
  if (feature === undefined || at === null || at.closest('input, textarea, [contenteditable="true"]') !== null) {
    return;
  }
  const card = at.closest<HTMLElement>('[data-card]')?.dataset['card'];
  const folder = at.closest<HTMLElement>('[data-folder-heading]')?.dataset['folderHeading'];
  if (card !== undefined) {
    event.preventDefault();
    startFeature(feature, { place: 'home', target: { kind: 'connection', connection: card as ConnectionId } });
  } else if (feature === 'connection.paste') {
    event.preventDefault();
    startFeature(feature, { place: 'home', ...(folder === undefined ? {} : { args: { folder } }) });
  }
}

/** Where a card dropped goes: the group of a folder, or the connections in no folder (`''`). */
function groupKey(group: CardGroup): string {
  return group.folder ?? '';
}

/** What dragging a card does: the group it would join is marked, and a drop moves it there (`home.drag-card`). */
function useCardDrag() {
  const dragged = useRef<ConnectionId | undefined>(undefined);
  const [over, setOver] = useState<string | undefined>(undefined);
  const card = (id: ConnectionId) => ({
    draggable: true as const,
    onDragStart: (event: DragEvent<HTMLElement>) => {
      dragged.current = id;
      event.dataTransfer.effectAllowed = 'move';
      event.dataTransfer.setData('text/plain', id);
    },
    onDragEnd: () => {
      dragged.current = undefined;
      setOver(undefined);
    },
  });
  const takes = (event: DragEvent<HTMLElement>, shown: CardGroup): void => {
    if (dragged.current === undefined) {
      return;
    }
    event.preventDefault();
    event.dataTransfer.dropEffect = 'move';
    setOver(groupKey(shown));
  };
  const group = (shown: CardGroup) => ({
    'data-drop-target': over === groupKey(shown) ? 'true' : undefined,
    onDragEnter: (event: DragEvent<HTMLElement>) => {
      takes(event, shown);
    },
    onDragOver: (event: DragEvent<HTMLElement>) => {
      takes(event, shown);
    },
    onDragLeave: (event: DragEvent<HTMLElement>) => {
      // Leaving a card for the group around it is not leaving the group: the pointer is still in it.
      if (!pointerInside(event)) {
        setOver((before) => (before === groupKey(shown) ? undefined : before));
      }
    },
    onDrop: (event: DragEvent<HTMLElement>) => {
      const id = dragged.current;
      dragged.current = undefined;
      setOver(undefined);
      if (id === undefined) {
        return;
      }
      event.preventDefault();
      const onto = event.target instanceof Element ? event.target.closest<HTMLElement>('[data-card]') : null;
      const ontoCard = onto?.dataset['card'];
      const args = ontoCard === undefined ? { folder: shown.folder ?? null } : { onto: ontoCard };
      startFeature('home.drag-card', { place: 'home', target: { kind: 'connection', connection: id }, args });
    },
  });
  return { card, group };
}

/** **Connections**: the groups of cards, with their keys and their drags. */
export function Connections(props: { readonly shown: WithConnections; readonly state: AppState }): React.JSX.Element {
  const { connections } = props.shown;
  const drag = useCardDrag();
  return (
    <section
      className={styles['section']}
      aria-labelledby="home-connections"
      onKeyDown={(event) => {
        moveBetweenCards(event);
        clipboardKey(event);
      }}
    >
      <h2 id="home-connections" className={styles['heading']}>
        {connections.heading}
      </h2>
      {connections.noMatch === undefined ? null : <p className={styles['muted']}>{connections.noMatch}</p>}
      {connections.groups.map((group) => (
        <div
          key={groupKey(group)}
          className={styles['folder']}
          data-feature="home.drag-card@home"
          {...drag.group(group)}
        >
          {group.folder === undefined ? null : (
            <div className={styles['folderHeading']} data-folder-heading={group.folder}>
              <button
                type="button"
                className={styles['folderName']}
                aria-expanded={!group.collapsed}
                data-feature="home.connections@home"
                onClick={() => {
                  startFeature('home.show', {
                    place: 'home',
                    args: { folder: group.folder ?? '', collapsed: !group.collapsed },
                  });
                }}
              >
                <span className={`codicon codicon-chevron-${group.collapsed ? 'right' : 'down'}`} aria-hidden="true" />
                {group.heading}
              </button>
              <FolderMenuButton folder={group.folder} place="home" />
            </div>
          )}
          {group.cards.length === 0 ? null : (
            <div className={styles['cards']}>
              {group.cards.map((card) => (
                <HomeCard key={card.id} card={card} state={props.state} drag={drag.card(card.id)} />
              ))}
            </div>
          )}
        </div>
      ))}
    </section>
  );
}
