/**
 * The toolbar of the Relationship diagram (`@toolbar`): the count, **Sample**, **Keys only**, **Refresh**; then **−**,
 * **+**, **Fit**, **Reset layout**, **Copy Mermaid** and **Save SVG…**. And **Relations (9)** (`@list`), a list that
 * folds, whose lines select their relation.
 */
import {
  zoomSteps,
  type DiagramControl,
  type DiagramSample,
  type DiagramView,
} from '../../../features/relation/diagram';
import { Select } from '../../components/select';
import { Checkbox } from '../../components/checkbox';
import { Button } from '../../components/button';
import { text } from '../../../features/relation/text';
import type { ReferenceGraph, Relation } from '../../../features/relation/types';
import { changeOptions, exportDiagram, layOutAgain, sample } from './diagram-changes';
import { fit, zoomStep } from './diagram-moves';
import styles from './diagram-page.module.css';

function Control(props: { readonly control: DiagramControl; readonly onClick: () => void }) {
  const { control } = props;
  return (
    <Button
      title={control.hint}
      // A symbol (`−`, `+`) is named by its hint; a word is its own name, and the hint describes it.
      {...(control.label.length === 1 ? { 'aria-label': control.hint } : {})}
      disabled={!control.enabled}
      {...(control.element === undefined ? {} : { 'data-feature': control.element })}
      onClick={props.onClick}
    >
      {control.label}
    </Button>
  );
}

/** The two rows of the toolbar. */
export function DiagramToolbar(props: {
  readonly tabId: string;
  readonly shown: DiagramView;
  readonly graph: ReferenceGraph | undefined;
  readonly page: () => DOMRect | undefined;
}) {
  const { tabId, shown, graph, page } = props;
  const controls = shown.controls;
  return (
    <>
      <div className={styles['toolbar']} role="toolbar" aria-label={text.diagram.page}>
        <span className={styles['count']} role="status">
          {shown.count}
        </span>
        <label className={styles['field']} title={shown.sample.hint}>
          <span>{shown.sample.label}</span>
          <Select
            aria-label={shown.sample.label}
            value={String(shown.sample.choices.find((choice) => choice.chosen)?.value ?? 100)}
            options={shown.sample.choices.map((choice) => ({ value: String(choice.value), label: choice.label }))}
            onChange={(chosen) => {
              const size = Number(chosen) as DiagramSample;
              changeOptions(tabId, (kept) => ({ ...kept, sample: size }));
              sample(tabId);
            }}
          />
        </label>
        <span title={shown.keysOnly.hint}>
          <Checkbox
            checked={shown.keysOnly.on}
            label={shown.keysOnly.label}
            onChange={(keysOnly) => {
              layOutAgain(tabId, (kept) => ({ ...kept, keysOnly }));
            }}
          />
        </span>
        <Control
          control={controls.refresh}
          onClick={() => {
            sample(tabId);
          }}
        />
      </div>
      <div className={styles['toolbar']} role="toolbar" aria-label={text.diagram.viewRow}>
        <Control
          control={controls.zoomOut}
          onClick={() => {
            zoomStep(tabId, zoomSteps.out, page());
          }}
        />
        <Control
          control={controls.zoomIn}
          onClick={() => {
            zoomStep(tabId, zoomSteps.in, page());
          }}
        />
        <Control
          control={controls.fit}
          onClick={() => {
            if (shown.drawing !== undefined) {
              fit(tabId, shown.drawing, page());
            }
          }}
        />
        <Control
          control={controls.resetLayout}
          onClick={() => {
            layOutAgain(tabId);
          }}
        />
        <span className={styles['gap']} />
        <Control
          control={controls.copyMermaid}
          onClick={() => {
            if (graph !== undefined) {
              exportDiagram(tabId, 'relation.export-mermaid', graph);
            }
          }}
        />
        <Control
          control={controls.saveSvg}
          onClick={() => {
            if (graph !== undefined) {
              exportDiagram(tabId, 'relation.export-svg', graph);
            }
          }}
        />
      </div>
    </>
  );
}

/** **Relations (9)**: one line per relation, which selects it. */
export function DiagramList(props: {
  readonly tabId: string;
  readonly list: NonNullable<DiagramView['list']>;
  readonly relations: readonly Relation[];
  readonly onRelation: (at: number, from: string, to: string) => void;
}) {
  const { list, relations } = props;
  return (
    <details className={styles['list']} open>
      <summary>{list.title}</summary>
      {list.empty === undefined ? null : <p className={styles['muted-line']}>{list.empty}</p>}
      <ul className={styles['lines']}>
        {list.lines.map((line, at) => (
          <li key={`${line.text} ${String(at)}`}>
            <button
              type="button"
              className={styles['line']}
              aria-pressed={line.selected}
              onClick={() => {
                const relation = relations[at];
                if (relation !== undefined) {
                  props.onRelation(at, relation.from, relation.to);
                }
              }}
            >
              {line.text}
            </button>
          </li>
        ))}
      </ul>
    </details>
  );
}
