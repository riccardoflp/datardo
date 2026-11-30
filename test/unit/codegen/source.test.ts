import { describe, expect, it } from 'vitest';
import { codeQuery, type CodeSource } from '../../../src/features/codegen/source';
import { generatedCode } from '../../../src/features/codegen/types';
import { chartStages } from '../../../src/features/chart/pipeline';
import type { ChartOptions, EditorStage, ParsedText } from '../../../src/features/chart/types';
import type { Json } from '../../../src/shared/engine-request';
import { findExample, int, pipelineStages } from './queries';

const on = { database: 'shop', collection: 'orders' };
const empty: ParsedText = { kind: 'empty' };

function value(json: Json): ParsedText {
  return { kind: 'value', value: json };
}

function find(filter: ParsedText, projection: ParsedText = empty, sort: ParsedText = empty): CodeSource {
  return { ...on, kind: 'find', filter, projection, sort };
}

function stages(enabled: readonly boolean[] = [true, true, true, true]): readonly EditorStage[] {
  return pipelineStages.map((stage, index) => {
    const [name, body] = Object.entries(stage as Record<string, Json>)[0] ?? ['', null];
    return { name, body: value(body), enabled: enabled[index] ?? true };
  });
}

const bar: ChartOptions = { type: 'bar', first: 'status', value: 'count', limit: 20 };
const totalAtLeast100 = { total: { $gte: int(100) } };

describe('codegen.source', () => {
  it('gives the find example as a find with its three documents, with their types', () => {
    const result = codeQuery(
      find(value(findExample.filter), value(findExample.projection ?? {}), value(findExample.sort ?? {})),
    );
    expect(result).toEqual({ kind: 'code', query: findExample, ...on, title: 'find' });
  });

  it('leaves out a sort of {} and an empty projection', () => {
    expect(codeQuery(find(value({ status: 'paid' }), empty, value({})))).toEqual({
      kind: 'code',
      query: { kind: 'find', filter: { status: 'paid' } },
      ...on,
      title: 'find',
    });
  });

  it('gives a find of {} when nothing is typed', () => {
    expect(codeQuery(find(empty))).toMatchObject({ kind: 'code', query: { kind: 'find', filter: {} } });
  });

  it('leaves out a disabled stage and counts the others in the title', () => {
    const result = codeQuery({ ...on, kind: 'aggregate', stages: stages([true, true, false, true]) });
    expect(result).toEqual({
      kind: 'code',
      query: { kind: 'aggregate', pipeline: [pipelineStages[0], pipelineStages[1], pipelineStages[3]] },
      ...on,
      title: 'aggregate (3 stages)',
    });
    const one = codeQuery({ ...on, kind: 'aggregate', stages: stages([true, false, false, false]) });
    expect(one).toMatchObject({ title: 'aggregate (1 stage)' });
  });

  it('writes every enabled stage, whatever stage is shown', () => {
    expect(codeQuery({ ...on, kind: 'aggregate', stages: stages() })).toMatchObject({
      query: { kind: 'aggregate', pipeline: pipelineStages },
      title: 'aggregate (4 stages)',
    });
  });

  it('writes a chart of the filter as its $match and the stages of the chart, titled bar chart', () => {
    const result = codeQuery({
      ...on,
      kind: 'chart',
      chart: bar,
      source: { kind: 'filter', filter: value(totalAtLeast100) },
    });
    expect(result).toEqual({
      kind: 'code',
      query: { kind: 'aggregate', pipeline: [{ $match: totalAtLeast100 }, ...chartStages(bar)] },
      ...on,
      title: 'bar chart',
    });
  });

  it('writes a chart of a pipeline shown up to its second stage with two stages before the chart', () => {
    const result = codeQuery({
      ...on,
      kind: 'chart',
      chart: bar,
      source: { kind: 'pipeline', stages: stages(), shown: 1 },
    });
    expect(result).toMatchObject({
      query: { kind: 'aggregate', pipeline: [pipelineStages[0], pipelineStages[1], ...chartStages(bar)] },
    });
    const histogram = codeQuery({
      ...on,
      kind: 'chart',
      chart: { ...bar, type: 'histogram' },
      source: { kind: 'filter', filter: empty },
    });
    expect(histogram).toMatchObject({ title: 'histogram chart' });
  });

  it('says a projection that is not a document is not an object', () => {
    expect(codeQuery(find(empty, value('total')))).toEqual({
      kind: 'invalid',
      message: 'Invalid query: Project must be an object',
    });
    expect(codeQuery(find(value([int(1)])))).toEqual({
      kind: 'invalid',
      message: 'Invalid query: Filter must be an object',
    });
    expect(codeQuery(find(empty, empty, value(int(1))))).toEqual({
      kind: 'invalid',
      message: 'Invalid query: Sort must be an object',
    });
  });

  it("says the parser's message for a filter that does not parse", () => {
    const message = 'Unexpected end of input at line 1, column 6';
    expect(codeQuery(find({ kind: 'invalid', message }))).toEqual({
      kind: 'invalid',
      message: `Invalid query: ${message}`,
    });
  });

  it('writes the name of a view of the tab', () => {
    const result = codeQuery({ ...find(empty), collection: 'paidOrders' });
    if (result.kind !== 'code') {
      throw new Error(result.message);
    }
    const code = generatedCode('nodejs', result.query, {
      database: 'shop',
      collection: result.collection,
      program: false,
    });
    expect(code).toContain('.collection("paidOrders")');
  });
});

describe('codegen.source', () => {
  /** The filter `{ name: "mario" }` with a collation and a hint as typed in **Options**. */
  const withOptions = (collation: ParsedText, hint: string): CodeSource => ({
    ...on,
    kind: 'find',
    filter: value({ name: 'mario' }),
    projection: empty,
    sort: empty,
    collation,
    hint,
  });
  const italian = value({ locale: 'it', strength: int(1) });
  const languages = ['mongosh', 'nodejs', 'python', 'java', 'csharp', 'go'] as const;
  const codeIn = (language: (typeof languages)[number], source: CodeSource, program = false): string => {
    const result = codeQuery(source);
    if (result.kind !== 'code') {
      throw new Error(result.message);
    }
    return generatedCode(language, result.query, { ...on, program });
  };

  it('gives a find with the collation and the hint, and its mongosh line', () => {
    const source = withOptions(italian, 'status_1');
    expect(codeQuery(source)).toEqual({
      kind: 'code',
      query: {
        kind: 'find',
        filter: { name: 'mario' },
        collation: { locale: 'it', strength: int(1) },
        hint: 'status_1',
      },
      ...on,
      title: 'find',
    });
    expect(codeIn('mongosh', source)).toBe(
      'db.getCollection("orders").find({ name: "mario" }).collation({ locale: "it", strength: 1 }).hint("status_1");\n',
    );
    expect(codeQuery(withOptions(italian, '"status_1"'))).toEqual(codeQuery(source));
  });

  it('writes the collation and the hint in Python, Java, C#, Go and Node.js', () => {
    const source = withOptions(italian, 'status_1');
    const python = codeIn('python', source);
    expect(python).toContain('collation = {"locale": "it", "strength": 1}\n');
    expect(python).toContain('hint = "status_1"\n');
    expect(python).toContain('cursor = client["shop"]["orders"].find(query, collation=collation, hint=hint)');
    const java = codeIn('java', source);
    expect(java).toContain(
      'Collation collation = Collation.builder().locale("it").collationStrength(CollationStrength.PRIMARY).build();',
    );
    expect(java).toContain('collection.find(filter).collation(collation).hintString("status_1")');
    const whole = codeIn('java', source, true);
    expect(whole).toContain('import com.mongodb.client.model.Collation;\n');
    expect(whole).toContain('import com.mongodb.client.model.CollationStrength;\n');
    const csharp = codeIn('csharp', source);
    expect(csharp).toContain(
      'var options = new FindOptions { Collation = new Collation("it", strength: CollationStrength.Primary), Hint = "status_1" };',
    );
    expect(csharp).toContain('collection.Find(filter, options).ToList()');
    const go = codeIn('go', source);
    expect(go).toContain('collation := &options.Collation{Locale: "it", Strength: 1}\n');
    expect(go).toContain('hint := "status_1"\n');
    expect(go).toContain('opts := options.Find().SetCollation(collation).SetHint(hint)');
    const nodejs = codeIn('nodejs', source);
    expect(nodejs).toContain('const collation = { locale: "it", strength: 1 };\nconst hint = "status_1";\n');
    expect(nodejs).toContain('.find(filter, { collation, hint })');
  });

  it('writes a hint by keys as pairs in Python and as a document in mongosh', () => {
    const source = withOptions(empty, '{ status: 1 }');
    expect(codeIn('python', source)).toContain('hint = [("status", 1)]\n');
    expect(codeIn('mongosh', source)).toMatch(/\.hint\(\{ status: 1 \}\);\n$/);
    expect(codeIn('java', source)).toContain('Document hint = new Document("status", 1);');
    expect(codeIn('csharp', source)).toContain('Hint = new BsonDocument("status", 1) };');
    expect(codeIn('go', source)).toContain('hint := bson.D{{Key: "status", Value: 1}}');
  });

  it('writes only the named options of a collation in Java, C# and Go, and the collation as typed in mongosh', () => {
    const odd = withOptions(value({ locale: 'it', strength: int(7), colour: 'red' }), '');
    expect(codeIn('java', odd)).toContain('Collation.builder().locale("it").build()');
    expect(codeIn('go', odd)).toContain('&options.Collation{Locale: "it"}');
    expect(codeIn('csharp', odd)).toContain('new Collation("it")');
    expect(codeIn('mongosh', odd)).toMatch(/\.collation\(\{ locale: "it", strength: 7, colour: "red" \}\);\n$/);
    const full = withOptions(
      value({
        locale: 'en',
        caseLevel: true,
        caseFirst: 'upper',
        strength: int(2),
        numericOrdering: true,
        alternate: 'shifted',
        maxVariable: 'punct',
        normalization: false,
        backwards: true,
      }),
      '',
    );
    expect(codeIn('java', full)).toContain(
      'Collation.builder().locale("en").caseLevel(true).collationCaseFirst(CollationCaseFirst.UPPER).collationStrength(CollationStrength.SECONDARY).numericOrdering(true).collationAlternate(CollationAlternate.SHIFTED).collationMaxVariable(CollationMaxVariable.PUNCT).normalization(false).backwards(true).build()',
    );
    expect(codeIn('csharp', full)).toContain(
      'new Collation("en", caseLevel: true, caseFirst: CollationCaseFirst.Upper, strength: CollationStrength.Secondary, numericOrdering: true, alternate: CollationAlternate.Shifted, maxVariable: CollationMaxVariable.Punctuation, normalization: false, backwards: true)',
    );
    expect(codeIn('go', full)).toContain(
      '&options.Collation{Locale: "en", CaseLevel: true, CaseFirst: "upper", Strength: 2, NumericOrdering: true, Alternate: "shifted", MaxVariable: "punct", Normalization: false, Backwards: true}',
    );
    const noLocale = withOptions(value({ strength: int(1) }), '');
    for (const language of ['java', 'csharp', 'go'] as const) {
      expect(codeIn(language, noLocale)).toBe(codeIn(language, withOptions(empty, '')));
    }
  });

  /** The Python program is checked here, not run: the unit tests start no Python and no driver. */
  it('passes the same collation and hint to find in the Python program as the query sends', () => {
    const whole = codeIn('python', withOptions(italian, 'status_1'), true);
    expect(whole).toContain('collection = client["shop"]["orders"]\n');
    expect(whole).toContain('collation = {"locale": "it", "strength": 1}\nhint = "status_1"\n');
    expect(whole).toContain('for doc in collection.find(query, collation=collation, hint=hint):\n');
  });

  it('leaves out an empty collation and hint, and keys that are empty', () => {
    const none = codeQuery(withOptions(empty, ''));
    expect(codeQuery(withOptions(value({}), '  '))).toEqual(none);
    expect(codeQuery(withOptions(empty, '{}'))).toEqual(none);
    expect(codeQuery(find(value({ name: 'mario' })))).toEqual(none);
    const name = 'a"); db.dropDatabase(); ("';
    for (const language of languages) {
      expect(codeIn(language, withOptions(empty, JSON.stringify(name)))).toContain(JSON.stringify(name));
    }
  });

  it('says a collation that is not a document and a hint that is no name are invalid', () => {
    expect(codeQuery(withOptions(value('it'), ''))).toEqual({
      kind: 'invalid',
      message: 'Invalid query: Collation must be an object',
    });
    expect(codeQuery(withOptions(empty, '""'))).toEqual({
      kind: 'invalid',
      message: 'Invalid query: Hint must be the name of an index or its keys, e.g. { status: 1 }',
    });
    expect(codeQuery(withOptions(empty, '{ status: ')).kind).toBe('invalid');
  });
});
