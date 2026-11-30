/**
 * The mode switch of the query bar (`query.mode`): the segmented control **Find** | **Aggregate**, the mode in use
 * pressed. `Left` and `Right` move the focus between its two buttons, `Enter` or `Space` chooses one; choosing the
 * mode the tab is already in does nothing. **Aggregate** is drawn once the aggregate area is built.
 */
import { Segmented } from '../components/segmented';
import type { BarView } from '../../features/query/bar';
import type { QueryMode } from '../../features/query/types';
import { isBuilt } from './built';
import { switchMode } from './bar-actions';
import type { CollectionRef } from './collection-reads';

/** The modes a tab can switch to: Aggregate needs the pipeline editor of the aggregate area. */
const modeFeatures = { find: 'query.run', aggregate: 'aggregate.show' } as const;

/** The mode switch. */
export function ModeSwitch({
  mode,
  collectionRef,
}: {
  readonly mode: BarView['mode'];
  readonly collectionRef: CollectionRef;
}): React.JSX.Element {
  const entries = mode.entries.filter((entry) => isBuilt(modeFeatures[entry.mode]));
  const current = entries.find((entry) => entry.ticked)?.mode;
  return (
    <Segmented<QueryMode>
      label={mode.name}
      value={current}
      choices={entries.map((entry) => ({
        value: entry.mode,
        label: entry.label,
        tip: entry.tip,
        element: mode.element,
      }))}
      onChange={(chosen) => {
        if (chosen !== current) {
          switchMode(collectionRef, chosen);
        }
      }}
    />
  );
}
