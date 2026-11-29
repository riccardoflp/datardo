/**
 * The rewriting of a playground's script so that it reads like mongosh, without `await` (`playground.rewrite`, D87).
 * The script is parsed with Babel, its tree is changed and written back as code, every statement on its line, so that
 * an error thrown while running reports the script's own line. Ported from `src/playground/rewrite.ts ›
 * rewritePlayground` of Mongoster 0.11.0.
 *
 * The script becomes the body of an async function where every call is awaited where it is (`x.findOne().n` runs as
 * `(await x.findOne()).n`), as are expression statements and initializers, and the value of a last expression
 * statement is returned. Awaiting goes through {@link resolveName}, which leaves the runtime's cursors alone.
 *
 * A function of the script that is not async waits by itself: its body runs in an async function called at once, where
 * a call is awaited only when it gave a promise; a body that meets none has finished when that call returns, and the
 * function gives its value as it always did ({@link finishName}), else the promise of it. The methods of an array that
 * call a function go through {@link iterateName}; where nothing can wait, a call whose result is used at once goes
 * through {@link syncName}, which says so when that result is a promise.
 */
import { generate } from '@babel/generator';
import * as t from '@babel/types';
import { parsedScript, type ScriptSyntaxError } from './parse';
import {
  arithmetic,
  hasCalls,
  isCall,
  isFunction,
  isOptional,
  iteration,
  methodName,
  needsValue,
  neverFunctions,
  neverPromises,
  promiseMethods,
  replaceChildren,
  type FunctionNode,
} from './rewrite-nodes';

/** The variable that holds the value of the script's last expression. */
export const resultName = '__datardoResult';

/** The function every awaited value goes through: it gives back a cursor of the runtime as it is. */
export const resolveName = '__datardoResolve';

/** The function the object of `forEach`, `map`… goes through, which waits for the function given to it. */
export const iterateName = '__datardoIterate';

/** The function a call goes through where nothing can wait, which names it when it gives a promise. */
export const syncName = '__datardoSync';

/** The function that gives what a function that waits by itself returns. */
export const finishName = '__datardoFinish';

/** In a function that waits by itself: what its body did (`v` returned, `e` thrown, `d` done), and `x`, the call. */
const stateName = '__datardoState';

/** The error caught in a function that waits by itself. */
const errorName = '__datardoError';

/** The longest text of a call quoted in an error. */
const quotedLength = 60;

/** A script rewritten: the source of an async function expression that runs it, or the syntax error. */
export type RewrittenScript = { readonly kind: 'rewritten'; readonly code: string } | ScriptSyntaxError;

/**
 * How the calls of a piece of code are waited for: `always` in the script and in async functions, `ifPromise` in a
 * function that waits by itself, `guard` where nothing can wait (`where` names that place for the error; empty where
 * there is no call to guard).
 */
interface Scope {
  readonly mode: 'always' | 'ifPromise' | 'guard';
  readonly where: string;
}

const always: Scope = { mode: 'always', where: '' };
const ifPromise: Scope = { mode: 'ifPromise', where: '' };

function guarded(where: string): Scope {
  return { mode: 'guard', where };
}

function id(name: string): t.Identifier {
  return t.identifier(name);
}

function state(key: string): t.MemberExpression {
  return t.memberExpression(id(stateName), id(key));
}

function set(key: string, value: t.Expression): t.AssignmentExpression {
  return t.assignmentExpression('=', state(key), value);
}

/** A node changed by the rewriting, as the expression it stands for. */
function expression(node: t.Node): t.Expression {
  return node as t.Expression;
}

/** Rewrites a script: `(async () => { let V; <the script>; return V; })();`, on the lines of the script. */
export function rewrittenScript(source: string): RewrittenScript {
  const parsed = parsedScript(source);
  if (parsed.kind === 'syntax-error') {
    return parsed;
  }
  const body = [
    t.variableDeclaration('let', [t.variableDeclarator(id(resultName))]),
    ...new Rewriter(source).script(parsed.program),
    t.returnStatement(id(resultName)),
  ];
  const run = t.callExpression(t.arrowFunctionExpression([], t.blockStatement(body), true), []);
  // No comments: a line comment would take in what is written after it on its line.
  return { kind: 'rewritten', code: generate(t.expressionStatement(run), { retainLines: true, comments: false }).code };
}

/** Changes the tree of a script in place. */
class Rewriter {
  constructor(private readonly source: string) {}

  script(program: t.Program): t.Statement[] {
    // A directive stays what it was among the statements, a string that does nothing: the script is not made strict
    // by being wrapped.
    const directives = program.directives.map((each) =>
      this.at(each, t.expressionStatement(t.stringLiteral(each.value.value))),
    );
    const last = program.body.length - 1;
    const body = program.body.map((statement, index) => {
      if (index !== last || statement.type !== 'ExpressionStatement') {
        return this.visit(statement, always) as t.Statement;
      }
      // The value of the last expression is the result.
      const value = this.awaited(this.visit(statement.expression, always, true), always);
      return this.at(statement, t.expressionStatement(t.assignmentExpression('=', id(resultName), value)));
    });
    return [...directives, ...body];
  }

  /** A new node on the lines of the one it stands for. */
  private at<T extends t.Node>(from: t.Node, node: T): T {
    node.loc = from.loc ?? null;
    return node;
  }

  /** The node as it is to run: itself, changed inside, or what stands for it. `whole`: who asked awaits it. */
  private visit(node: t.Node, scope: Scope, whole = false): t.Node {
    if (isFunction(node)) {
      this.function(node, scope);
      return node;
    }
    const changed = this.expressionRule(node, scope, whole) ?? this.otherRule(node, scope);
    if (changed !== undefined) {
      return changed;
    }
    this.children(node, scope);
    return node;
  }

  /** The expressions the rewriting changes: calls and what reads or uses their result. Undefined for another node. */
  private expressionRule(node: t.Node, scope: Scope, whole: boolean): t.Node | undefined {
    if (node.type === 'CallExpression') {
      return this.call(node, scope, whole);
    }
    if (node.type === 'TaggedTemplateExpression') {
      this.children(node, scope);
      return whole ? node : this.awaited(node, scope);
    }
    if (node.type === 'OptionalCallExpression' || node.type === 'OptionalMemberExpression') {
      this.chain(node, scope);
      return node.type === 'OptionalMemberExpression' || whole ? node : this.awaited(node, scope);
    }
    if (node.type === 'MemberExpression') {
      return this.member(node, scope);
    }
    if (node.type === 'BinaryExpression') {
      node.left = this.operand(node.left, node.operator, scope) as t.Expression;
      node.right = this.operand(node.right, node.operator, scope) as t.Expression;
      return node;
    }
    if (node.type === 'UnaryExpression') {
      node.argument = this.operand(node.argument, node.operator, scope) as t.Expression;
      return node;
    }
    return undefined;
  }

  /** The statements, declarators and parts of a class the rewriting changes. Undefined for another node. */
  private otherRule(node: t.Node, scope: Scope): t.Node | undefined {
    if (
      node.type === 'ClassProperty' ||
      node.type === 'ClassPrivateProperty' ||
      node.type === 'ClassAccessorProperty'
    ) {
      this.field(node, scope);
      return node;
    }
    if (node.type === 'StaticBlock') {
      this.children(node, guarded('a static block'));
      return node;
    }
    if (node.type === 'ExpressionStatement') {
      // In the script the value of the whole statement is awaited; a function that waits by itself only looks at its
      // calls, so that `i++` costs what it did.
      node.expression =
        scope.mode === 'always'
          ? this.awaited(this.visit(node.expression, scope, true), scope)
          : expression(this.visit(node.expression, scope));
      return node;
    }
    if (node.type === 'VariableDeclarator') {
      node.id = this.visit(node.id, scope) as t.LVal;
      if (node.init) {
        node.init = this.value(node.init, scope);
      }
      return node;
    }
    return node.type === 'ReturnStatement' ? this.returned(node, scope) : undefined;
  }

  private children(node: t.Node, scope: Scope): void {
    replaceChildren(node, (child) => this.visit(child, scope));
  }

  /** A field of a class: its key is worked out where the class is, its value when an object is made, which cannot wait. */
  private field(node: t.ClassProperty | t.ClassPrivateProperty | t.ClassAccessorProperty, scope: Scope): void {
    if (node.type !== 'ClassPrivateProperty' && node.computed) {
      node.key = expression(this.visit(node.key, scope));
    }
    if (node.value) {
      node.value = expression(this.visit(node.value, guarded('the value of a class field')));
    }
  }

  private returned(node: t.ReturnStatement, scope: Scope): t.Node {
    if (node.argument) {
      node.argument = this.value(node.argument, scope);
      // What a function that waits by itself returns is kept for who called it.
      if (scope.mode === 'ifPromise') {
        node.argument = set('v', node.argument);
      }
    }
    return node;
  }

  private call(node: t.CallExpression, scope: Scope, whole: boolean): t.Node {
    const callee = node.callee;
    node.callee = this.visit(callee, scope) as t.CallExpression['callee'];
    if (callee.type === 'CallExpression') {
      node.callee = this.guard(expression(node.callee), callee, scope);
    }
    this.arguments(node, scope);
    return whole ? node : this.awaited(node, scope);
  }

  private member(node: t.MemberExpression, scope: Scope): t.Node {
    const object = node.object;
    node.object = expression(this.visit(object, scope));
    if (node.computed) {
      node.property = expression(this.visit(node.property, scope));
    }
    const property = node.property;
    const handled = !node.computed && property.type === 'Identifier' && promiseMethods.has(property.name);
    if (object.type === 'CallExpression' && !handled) {
      node.object = this.guard(node.object, object, scope);
    }
    return node;
  }

  /** An operand of an operator: a call there is guarded when the operator does arithmetic or compares. */
  private operand(node: t.Node, operator: string, scope: Scope): t.Node {
    const visited = this.visit(node, scope);
    return node.type === 'CallExpression' && arithmetic.has(operator)
      ? this.guard(expression(visited), node, scope)
      : visited;
  }

  /**
   * A value awaited as a whole in the script (an initializer, a returned value), unless it cannot be a promise; a call
   * is awaited as any call. Functions and classes keep the name they get from the variable.
   */
  private value(node: t.Expression, scope: Scope): t.Expression {
    if (scope.mode !== 'always' || isCall(node) || neverPromises.has(node.type)) {
      return expression(this.visit(node, scope));
    }
    return this.awaited(this.visit(node, scope, true), scope);
  }

  /** The value of `node`, waited for as the scope can. */
  private awaited(node: t.Node, scope: Scope): t.Expression {
    const value = expression(node);
    if (scope.mode === 'always') {
      return t.awaitExpression(t.callExpression(id(resolveName), [value]));
    }
    if (scope.mode === 'guard') {
      return value;
    }
    // `(state.x = call) != null && typeof state.x.then === "function" ? await state.x : state.x`: no `await`, which
    // always lets other code run first, unless there is a promise to wait for.
    const isPromise = t.logicalExpression(
      '&&',
      t.binaryExpression('!=', set('x', value), t.nullLiteral()),
      t.binaryExpression(
        '===',
        t.unaryExpression('typeof', t.memberExpression(state('x'), id('then'))),
        t.stringLiteral('function'),
      ),
    );
    return t.conditionalExpression(isPromise, t.awaitExpression(state('x')), state('x'));
  }

  /** `__datardoSync(call, "its text", "where")` where nothing can wait, for a call whose result is used at once. */
  private guard(visited: t.Expression, call: t.Node, scope: Scope): t.Expression {
    if (scope.mode !== 'guard' || scope.where === '') {
      return visited;
    }
    const text = this.source.slice(call.start ?? 0, call.end ?? 0).replace(/\s+/gu, ' ');
    const quoted = text.length > quotedLength ? `${text.slice(0, quotedLength - 1)}…` : text;
    return t.callExpression(id(syncName), [visited, t.stringLiteral(quoted), t.stringLiteral(scope.where)]);
  }

  /**
   * The arguments of a call. A function written in place is async for `….withTransaction(fn)`, so that
   * `session.withTransaction(() => { coll.insertOne(…) })` waits for every write before committing, and cannot wait
   * for `sort` or `replace`, which use its value at once. The object of an iteration method goes through
   * `__datardoIterate`, unless its function is written async: `Promise.all(list.map(async …))` keeps running for all
   * the elements at once.
   */
  private arguments(call: t.CallExpression | t.OptionalCallExpression, scope: Scope): void {
    const callee = call.callee;
    const name = methodName(callee);
    const first = call.arguments[0];
    const iterates =
      name !== undefined &&
      iteration.has(name) &&
      first !== undefined &&
      !neverFunctions.has(first.type) &&
      !(isFunction(first) && first.async);
    call.arguments = call.arguments.map((argument, index) => {
      const inPlace =
        (argument.type === 'FunctionExpression' || argument.type === 'ArrowFunctionExpression') && !argument.generator;
      if (inPlace && index === 0 && name === 'withTransaction') {
        argument.async = true;
      } else if (inPlace && !argument.async && name !== undefined && needsValue.has(name)) {
        this.body(argument, guarded(`the function given to ${name}()`));
        return argument;
      }
      return this.visit(argument, scope) as (typeof call.arguments)[number];
    });
    // Not `super`, and not inside an optional chain, which must keep stopping early.
    const member = callee.type === 'MemberExpression' || callee.type === 'OptionalMemberExpression';
    if (iterates && member && callee.object.type !== 'Super' && !isOptional(callee.object)) {
      callee.object = t.callExpression(id(iterateName), [callee.object, t.stringLiteral(name)]);
    }
  }

  /**
   * An optional chain (`a?.b().c`). A call after the `?.` cannot be awaited alone without losing the chain's short
   * circuit: the chain is awaited as a whole by who asked, when it ends with a call.
   */
  private chain(node: t.OptionalCallExpression | t.OptionalMemberExpression, scope: Scope): void {
    if (node.type === 'OptionalCallExpression') {
      const link = node.callee;
      if (isOptional(link)) {
        this.chain(link, scope);
      } else {
        node.callee = expression(this.visit(link, scope));
      }
      this.arguments(node, scope);
      return;
    }
    const link = node.object;
    if (isOptional(link)) {
      this.chain(link, scope);
    } else {
      node.object = expression(this.visit(link, scope));
    }
    if (node.computed) {
      node.property = expression(this.visit(node.property, scope));
    }
  }

  /** A function of the script. */
  private function(node: FunctionNode, outer: Scope): void {
    if ('computed' in node && node.computed) {
      node.key = expression(this.visit(node.key, outer));
    }
    const kind = 'kind' in node ? placeOfKind(node.kind) : '';
    if (node.async) {
      this.body(node, always);
    } else if (node.generator) {
      this.body(node, guarded('a generator'));
    } else if (kind !== '') {
      this.body(node, guarded(kind));
    } else if (!hasCalls(node.body)) {
      // Nothing to wait for: the function is left as it is (the functions inside it are looked at).
      this.body(node, guarded(''));
    } else {
      this.waiting(node);
    }
  }

  /** The body of a function, its parameters left alone: `await` is not allowed in them. */
  private body(node: FunctionNode, scope: Scope): void {
    if (node.body.type === 'BlockStatement') {
      this.children(node.body, scope);
    } else if (node.type === 'ArrowFunctionExpression') {
      node.body = this.value(node.body, scope);
    }
  }

  /**
   * A function that waits by itself:
   *
   *     function f(a) { const state = {}; return __datardoFinish(state, (async () => {
   *       try { …the body… } catch (error) { state.e = error; state.t = true } finally { state.d = true }
   *     })()) }
   *
   * The arrow function keeps `this` and `arguments`. An async function runs until its first `await` before its call
   * returns: with no promise met, `state.d` is set by then.
   */
  private waiting(node: FunctionNode): void {
    if (node.body.type !== 'BlockStatement') {
      node.body = t.blockStatement([this.at(node.body, t.returnStatement(node.body))]);
      if (node.type === 'ArrowFunctionExpression') {
        node.expression = false;
      }
    }
    const block = node.body;
    this.children(block, ifPromise);
    const failed = t.blockStatement([
      t.expressionStatement(set('e', id(errorName))),
      t.expressionStatement(set('t', t.booleanLiteral(true))),
    ]);
    const done = t.blockStatement([t.expressionStatement(set('d', t.booleanLiteral(true)))]);
    const attempt = t.tryStatement(t.blockStatement(block.body), t.catchClause(id(errorName), failed), done);
    const run = t.callExpression(t.arrowFunctionExpression([], t.blockStatement([attempt]), true), []);
    // The directives ("use strict") stay where they are, at the start of the function.
    block.body = [
      t.variableDeclaration('const', [t.variableDeclarator(id(stateName), t.objectExpression([]))]),
      t.returnStatement(t.callExpression(id(finishName), [id(stateName), run])),
    ];
  }
}

/** The place a method of this kind is, where nothing can wait; empty for one that can. */
function placeOfKind(kind: string): string {
  switch (kind) {
    case 'get':
      return 'a getter';
    case 'set':
      return 'a setter';
    case 'constructor':
      return 'a constructor';
    default:
      return '';
  }
}
