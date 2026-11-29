/**
 * The sections of a collection tab that its section bar holds besides the first ones: **Schema** (`schema.show`),
 * **Chart** (`chart.show`), and **More**, a menu with **Explain** (`explain.show`) and **Code** (`codegen.show`), which
 * reads as pressed while one of its sections is shown.
 */
import * as DropdownMenu from '@radix-ui/react-dropdown-menu';
import { Button } from '../../components/button';
import { text as chartText } from '../../../features/chart/text';
import { text as codeText } from '../../../features/codegen/text';
import { text as explainText } from '../../../features/explain/text';
import { text as schemaText } from '../../../features/schema/text';
import { startFeature } from '../../shell/intent';
import type { SectionPlace } from '../manage/section-actions';
import { askCode } from '../code/code-store';
import { menuClass } from '../../components/menu-button';

function startSection(
  place: SectionPlace,
  feature: 'schema.show' | 'explain.show' | 'chart.show' | 'codegen.show',
): void {
  startFeature(feature, {
    place: 'section-bar',
    target: {
      kind: 'collection',
      connection: place.connection,
      database: place.database,
      collection: place.collection,
    },
    args: { tab: place.tab },
  });
}

/** **Schema** in the section bar. */
export function SchemaButton({ place, section }: { readonly place: SectionPlace; readonly section: string }) {
  return (
    <Button
      weight="plain"
      data-feature="schema.show@section-bar"
      aria-pressed={section === 'schema'}
      onClick={() => {
        startSection(place, 'schema.show');
      }}
    >
      {schemaText.section}
    </Button>
  );
}

/** **Chart** in the section bar. */
export function ChartButton({ place, section }: { readonly place: SectionPlace; readonly section: string }) {
  return (
    <Button
      weight="plain"
      data-feature="chart.show@section-bar"
      aria-pressed={section === 'chart'}
      onClick={() => {
        startSection(place, 'chart.show');
      }}
    >
      {chartText.section}
    </Button>
  );
}

/** **More** in the section bar, and its menu. */
export function MoreMenu({ place, section }: { readonly place: SectionPlace; readonly section: string }) {
  return (
    <DropdownMenu.Root modal={false}>
      <DropdownMenu.Trigger asChild>
        <Button weight="plain" aria-pressed={section === 'explain' || section === 'code'}>
          {explainText.more} <span className="codicon codicon-chevron-down" aria-hidden="true" />
        </Button>
      </DropdownMenu.Trigger>
      <DropdownMenu.Portal>
        <DropdownMenu.Content className={menuClass('menu')} sideOffset={4} aria-label={explainText.more} align="start">
          <DropdownMenu.Item
            className={menuClass('item')}
            data-feature="explain.show@section-bar"
            onSelect={() => {
              startSection(place, 'explain.show');
            }}
          >
            {explainText.section}
          </DropdownMenu.Item>
          <DropdownMenu.Item
            className={menuClass('item')}
            data-feature="codegen.show@section-bar"
            onSelect={() => {
              // The code of the query of the tab, taken again as the section is shown.
              askCode(place.tab, { kind: 'query' });
              startSection(place, 'codegen.show');
            }}
          >
            {codeText.section}
          </DropdownMenu.Item>
        </DropdownMenu.Content>
      </DropdownMenu.Portal>
    </DropdownMenu.Root>
  );
}
