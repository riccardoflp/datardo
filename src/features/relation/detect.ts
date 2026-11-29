/**
 * Feature: relation.detect
 *
 * Decides, from the candidates and from what a lookup of their sampled values found, which fields refer to which
 * collection. The decision runs in the core (`core/features/src/relation/detect.rs`); the window keeps the line that
 * describes a relation ({@link relationText}).
 */
import { text } from './text';
import type { Relation } from './types';

/** How a relation is described in the list of the diagram, in tooltips and by the tool `describe_relations`. */
export function relationText(relation: Relation): string {
  if (relation.kind === 'view') {
    return text.relation.view(relation.from, relation.to);
  }
  const how = relation.several ? text.relation.manyToMany : text.relation.manyToOne;
  const found =
    relation.kind === 'dbref' ? text.relation.dbref : text.relation.found(relation.found, relation.lookedUp);
  return `${relation.from}.${relation.fieldLabel} → ${relation.to}.${relation.toField} · ${how} · ${found}`;
}
