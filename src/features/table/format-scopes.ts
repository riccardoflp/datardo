/**
 * Feature: table.format-scopes
 *
 * Which formatting rules color a collection's table, from the four formatting scopes (this collection, its database,
 * its connection, everywhere), in the order they are tried: the nearest first, so that a rule for one collection wins
 * over a rule for everywhere. Also which tabs a change of a scope reaches, and what a drop, a rename or the removal of
 * a connection does to the rules kept.
 */
import { formatScopes, type FormatRule, type FormatScope, type KeptFormatting } from '../../shared/formatting-rules';
import type { TableCollection } from './types';

/** A rule that reaches a collection, with the scope it is kept in. */
export interface ScopedRule {
  readonly rule: FormatRule;
  readonly scope: FormatScope;
}

/** The rules of a collection in the order they are tried, and the scopes it leaves out. */
export interface RulesOfCollection {
  readonly rules: readonly ScopedRule[];
  readonly off: readonly FormatScope[];
}

/** The rules of each of the four scopes that reach a collection. */
export type RulesByScope = Readonly<Record<FormatScope, readonly FormatRule[]>>;

function own<Value>(record: Readonly<Record<string, Value>>, key: string): Value | undefined {
  return Object.hasOwn(record, key) ? record[key] : undefined;
}

function placesOf(kept: KeptFormatting, where: TableCollection) {
  const connection = own(kept.connections, where.connection);
  const database = connection === undefined ? undefined : own(connection.databases, where.database);
  const collection = database === undefined ? undefined : own(database.collections, where.collection);
  return { connection, database, collection };
}

/** The rules of the four scopes that reach a collection, each list in its order, with none left out. */
export function rulesByScope(kept: KeptFormatting, where: TableCollection): RulesByScope {
  const { connection, database, collection } = placesOf(kept, where);
  return {
    collection: collection?.rules ?? [],
    database: database?.rules ?? [],
    connection: connection?.rules ?? [],
    global: kept.global,
  };
}

/** The rules of the four scopes in the order they are tried, without the scopes left out and the ids seen already. */
export function orderedRules(byScope: RulesByScope, off: readonly FormatScope[]): readonly ScopedRule[] {
  const seen = new Set<string>();
  const rules: ScopedRule[] = [];
  for (const scope of formatScopes.filter((each) => !off.includes(each))) {
    for (const rule of byScope[scope].filter((each) => !seen.has(each.id))) {
      seen.add(rule.id);
      rules.push({ rule, scope });
    }
  }
  return rules;
}

/**
 * Feature: table.format-scopes
 *
 * The rules that color a collection's table, in the order they are tried, each with its scope: scope by scope from
 * the nearest, each list in its order, without the scopes the collection leaves out; a rule whose id was seen in a
 * nearer scope is left out.
 */
export function rulesInOrder(kept: KeptFormatting, where: TableCollection): RulesOfCollection {
  const off = scopesOff(kept, where);
  return { rules: orderedRules(rulesByScope(kept, where), off), off };
}

/** The scopes a collection leaves out (a section's checkbox). */
export function scopesOff(kept: KeptFormatting, where: TableCollection): readonly FormatScope[] {
  return placesOf(kept, where).collection?.off ?? [];
}

/** How many rules that are on color a collection's table: the count of the **Formatting** button (`table.show`). */
export function rulesOn(kept: KeptFormatting, where: TableCollection): number {
  return rulesInOrder(kept, where).rules.filter((each) => each.rule.enabled !== false).length;
}

/** A collection's own rules, in their order (the scope **This collection**). */
export function collectionRules(kept: KeptFormatting, where: TableCollection): readonly FormatRule[] {
  return placesOf(kept, where).collection?.rules ?? [];
}
