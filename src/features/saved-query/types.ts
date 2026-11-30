/**
 * What the cards of the saved-query area share: a query or a pipeline as typed (`QueryText`), a saved query *for me*
 * or *in the folder*, a recent query, how they are read back from what the core gives, and the arguments that name
 * one.
 *
 * The shapes kept in the data folder are mirrored by `src/storage/saved-queries.ts` and
 * `src/storage/connection-state.ts`, which may not import this folder (R1.3); a unit test keeps them the same.
 */
import type { Json } from '../../shared/engine-request';
import type { Pin } from '../../shared/state/nav';
import { type Stage } from '../aggregate/types';
import type { QueryState, QueryTexts } from '../query/types';

export type { Stage };

/**
 * A find as typed in the query bar: its filter, sort and projection in mongosh syntax, and the collation and the hint
 * of **Options** (`query.find-options`), each only when it is not empty, so that a find kept before them reads the
 * same.
 */
export interface FindText {
  readonly kind: 'find';
  readonly filter: string;
  readonly sort: string;
  readonly projection: string;
  readonly collation?: string;
  readonly hint?: string;
}

/** A pipeline as the pipeline editor holds it: every stage, disabled ones included. */
export interface PipelineText {
  readonly kind: 'pipeline';
  readonly stages: readonly Stage[];
}

/** A query or a pipeline, as typed (glossary, "query", "pipeline"): texts, never parsed here. */
export type QueryText = FindText | PipelineText;

/** The content of a saved query file (`saved-query.parse-file`, `saved-query.file-format`). */
export interface QueryFile {
  readonly name: string;
  readonly description?: string;
  /** The name of the only connections it is listed on. Datardo never adds it and never removes it. */
  readonly connection?: string;
  readonly database: string;
  readonly collection: string;
  readonly query: QueryText;
}

/** A saved query for me: kept in Datardo's data for one connection. */
export interface MySavedQuery {
  readonly place: 'me';
  readonly name: string;
  readonly description?: string;
  readonly database: string;
  readonly collection: string;
  readonly query: QueryText;
  /** When it was saved, in milliseconds since 1970. */
  readonly at: number;
}

/** A saved query in the folder: a file of the connection's queries folder. */
export interface FolderSavedQuery extends QueryFile {
  readonly place: 'folder';
  /** Its path inside the queries folder, with `/`: `shop/orders/paid.json`. */
  readonly file: string;
}

/** A saved query (glossary, "saved query"). */
export type SavedQuery = MySavedQuery | FolderSavedQuery;

/** A recent query (glossary, "recent query"): a query or a pipeline that ran, and when it last ran. */
export interface RecentQuery {
  readonly query: QueryText;
  readonly at: number;
}

type Fields = Readonly<Record<string, unknown>>;

/** The fields of an object; empty for any other value. */
export function fieldsOf(value: unknown): Fields {
  return typeof value === 'object' && value !== null && !Array.isArray(value) ? (value as Fields) : {};
}

function textOf(fields: Fields, name: string): string {
  const value = fields[name];
  return typeof value === 'string' ? value : '';
}

function stageOf(value: unknown): Stage | undefined {
  const fields = fieldsOf(value);
  const { name, body } = fields;
  return typeof name === 'string' && typeof body === 'string'
    ? { name, body, enabled: fields['enabled'] !== false }
    : undefined;
}

/** A query read back from JSON (the arguments of a feature, a reply of the main process); `undefined` if not one. */
export function readQueryText(value: unknown): QueryText | undefined {
  const fields = fieldsOf(value);
  if (fields['kind'] === 'find') {
    const collation = textOf(fields, 'collation');
    const hint = textOf(fields, 'hint');
    return {
      kind: 'find',
      filter: textOf(fields, 'filter'),
      sort: textOf(fields, 'sort'),
      projection: textOf(fields, 'projection'),
      ...(collation === '' ? {} : { collation }),
      ...(hint === '' ? {} : { hint }),
    };
  }
  if (fields['kind'] !== 'pipeline' || !Array.isArray(fields['stages'])) {
    return undefined;
  }
  const stages = (fields['stages'] as readonly unknown[]).map(stageOf);
  return stages.every((stage) => stage !== undefined) ? { kind: 'pipeline', stages } : undefined;
}

/** A query as JSON, for the arguments of a step; a find's collation and hint only when they are not empty. */
export function queryJson(query: QueryText): Json {
  return query.kind === 'find'
    ? {
        kind: 'find',
        filter: query.filter,
        sort: query.sort,
        projection: query.projection,
        ...(query.collation === undefined || query.collation === '' ? {} : { collation: query.collation }),
        ...(query.hint === undefined || query.hint === '' ? {} : { hint: query.hint }),
      }
    : {
        kind: 'pipeline',
        stages: query.stages.map((stage) => ({ name: stage.name, body: stage.body, enabled: stage.enabled })),
      };
}

/** A saved query as `args.saved` names it, for the arguments of the controls that start a feature on it. */
export function savedRef(query: SavedQuery): Json {
  return query.place === 'me'
    ? { place: 'me', name: query.name }
    : { place: 'folder', name: query.name, file: query.file };
}

/**
 * The pin of a saved query (`nav.pin`, `saved-query.connection-list`): for one for me, its name and the query itself;
 * for one in the folder, the path of its file inside the queries folder, so that the pin follows the file.
 */
export function pinOfSaved(query: SavedQuery): Extract<Pin, { kind: 'saved-query' }> {
  const where = { kind: 'saved-query' as const, database: query.database, collection: query.collection };
  return query.place === 'me'
    ? { ...where, name: query.name, place: 'me', query: queryJson(query.query) }
    : { ...where, name: query.name, place: 'folder', file: query.file };
}

/** The find of the texts of a query bar, as `saved-query.save` and `saved-query.recent` take it. */
export function findOfTexts(texts: QueryTexts): FindText {
  return {
    kind: 'find',
    filter: texts.filter,
    sort: texts.sort,
    projection: texts.project,
    ...(texts.collation === '' ? {} : { collation: texts.collation }),
    ...(texts.hint === '' ? {} : { hint: texts.hint }),
  };
}

/**
 * Feature: saved-query.run, in the window
 *
 * The query bar with a find put back in it: its filter, sort, projection, collation and hint replace those of the
 * bar, an empty one emptying its field, the other fields kept; the row of **Collation** and **Hint** opens when either
 * is filled, and stays as it was otherwise.
 */
export function withFindLoaded(state: QueryState, find: FindText): QueryState {
  const collation = find.collation ?? '';
  const hint = find.hint ?? '';
  return {
    ...state,
    texts: { ...state.texts, filter: find.filter, sort: find.sort, project: find.projection, collation, hint },
    optionsOpen: state.optionsOpen || collation.trim() !== '' || hint.trim() !== '',
  };
}
