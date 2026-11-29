/**
 * The kinds of nodes the rewriting of a script tells apart (`playground.rewrite`), and how it goes down a node it has
 * no rule for. Ported from `src/playground/rewrite.ts` of Mongoster 0.11.0.
 */
import * as t from '@babel/types';

/** A function of the script, in any of its forms. */
export type FunctionNode =
  | t.FunctionDeclaration
  | t.FunctionExpression
  | t.ArrowFunctionExpression
  | t.ObjectMethod
  | t.ClassMethod
  | t.ClassPrivateMethod;

const functionTypes: ReadonlySet<string> = new Set([
  'FunctionDeclaration',
  'FunctionExpression',
  'ArrowFunctionExpression',
  'ObjectMethod',
  'ClassMethod',
  'ClassPrivateMethod',
]);

/** Whether a node is a function of the script. */
export function isFunction(node: t.Node): node is FunctionNode {
  return functionTypes.has(node.type);
}

/** Whether a node is a link of an optional chain. */
export function isOptional(node: t.Node): node is t.OptionalCallExpression | t.OptionalMemberExpression {
  return node.type === 'OptionalCallExpression' || node.type === 'OptionalMemberExpression';
}

/** Whether a node is a call: a call, an optional call or a tagged template. */
export function isCall(node: t.Node): boolean {
  return (
    node.type === 'CallExpression' || node.type === 'TaggedTemplateExpression' || node.type === 'OptionalCallExpression'
  );
}

/** Expressions whose value is never a promise (the calls inside them are awaited on their own). */
export const neverPromises: ReadonlySet<string> = new Set([
  'StringLiteral',
  'NumericLiteral',
  'BooleanLiteral',
  'NullLiteral',
  'RegExpLiteral',
  'BigIntLiteral',
  'TemplateLiteral',
  'ObjectExpression',
  'ArrayExpression',
  'UnaryExpression',
  'BinaryExpression',
  'UpdateExpression',
  'FunctionExpression',
  'ArrowFunctionExpression',
  'ClassExpression',
]);

/** The methods that call a function for the elements of an array, one after the other. */
export const iteration: ReadonlySet<string> = new Set([
  'forEach',
  'map',
  'filter',
  'find',
  'findIndex',
  'findLast',
  'findLastIndex',
  'some',
  'every',
  'flatMap',
  'reduce',
  'reduceRight',
]);

/** The methods that use the value of their function at once: it cannot wait. */
export const needsValue: ReadonlySet<string> = new Set(['sort', 'toSorted', 'replace', 'replaceAll']);

/** Reading these of a call's result is how a script handles a promise by itself. */
export const promiseMethods: ReadonlySet<string> = new Set(['then', 'catch', 'finally']);

/** A promise as an operand of these is never meant. */
export const arithmetic: ReadonlySet<string> = new Set([
  '+',
  '-',
  '*',
  '/',
  '%',
  '**',
  '<',
  '>',
  '<=',
  '>=',
  '&',
  '|',
  '^',
  '<<',
  '>>',
  '>>>',
  '~',
]);

/** What cannot be the function of an iteration method: the first argument of `db.c.find({ … })`. */
export const neverFunctions: ReadonlySet<string> = new Set([
  'ObjectExpression',
  'ArrayExpression',
  'StringLiteral',
  'NumericLiteral',
  'BooleanLiteral',
  'NullLiteral',
  'RegExpLiteral',
  'TemplateLiteral',
]);

/** The name of the method a call calls, when it is written `object.name(…)`. */
export function methodName(callee: t.Node): string | undefined {
  const member = callee.type === 'MemberExpression' || callee.type === 'OptionalMemberExpression';
  return member && !callee.computed && callee.property.type === 'Identifier' ? callee.property.name : undefined;
}

function isNode(value: unknown): value is t.Node {
  return typeof value === 'object' && value !== null && typeof (value as { readonly type?: unknown }).type === 'string';
}

/** The nodes under `node`, in the order of Babel's visitor keys. */
function childrenOf(node: t.Node): t.Node[] {
  const fields = node as unknown as Readonly<Record<string, unknown>>;
  const children: t.Node[] = [];
  for (const key of t.VISITOR_KEYS[node.type] ?? []) {
    const child = fields[key];
    for (const each of Array.isArray(child) ? (child as unknown[]) : [child]) {
      if (isNode(each)) {
        children.push(each);
      }
    }
  }
  return children;
}

/** Puts in place of each node under `node` what `change` gives for it. */
export function replaceChildren(node: t.Node, change: (child: t.Node) => t.Node): void {
  const fields = node as unknown as Record<string, unknown>;
  for (const key of t.VISITOR_KEYS[node.type] ?? []) {
    const child = fields[key];
    if (Array.isArray(child)) {
      fields[key] = (child as unknown[]).map((each) => (isNode(each) ? change(each) : each));
    } else if (isNode(child)) {
      fields[key] = change(child);
    }
  }
}

/** Whether the code of a function makes a call (the functions and classes inside it do not count). */
export function hasCalls(node: t.Node): boolean {
  if (isCall(node)) {
    return true;
  }
  return childrenOf(node).some((child) => !isFunction(child) && child.type !== 'ClassBody' && hasCalls(child));
}
