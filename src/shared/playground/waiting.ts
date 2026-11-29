/**
 * What the rewritten script calls to wait where the language would not (`playground.rewrite`, `playground.runtime`):
 * `__datardoIterate` for the methods of an array that call a function for each element, `__datardoSync` where nothing
 * can wait, and `__datardoFinish` for what a function that waits by itself gives. The runtime puts them in the context
 * of the script. Ported from `src/playground/rewrite.ts › iterate`, `checkSync` and `finish` of Mongoster 0.11.0.
 */

/** A function of the script, as the runtime calls it. */
type Callback = (this: unknown, ...args: unknown[]) => unknown;

function isPromise(value: unknown): value is PromiseLike<unknown> {
  return value !== null && value !== undefined && typeof (value as { readonly then?: unknown }).then === 'function';
}

function never(): boolean {
  return false;
}

/** What a function that waits by itself keeps of its body (`playground.rewrite`). */
export interface FunctionState {
  /** The body is done. */
  d?: boolean;
  /** It threw `e`. */
  t?: boolean;
  e?: unknown;
  /** It returned `v`. */
  v?: unknown;
}

/**
 * `__datardoFinish`: what a function that waits by itself gives. Its value, or its error, when the body is done; the
 * promise of it when the body stopped to wait.
 */
export function finish(state: FunctionState, body: Promise<void>): unknown {
  const settle = (): unknown => {
    if (state.t === true) {
      throw state.e;
    }
    return state.v;
  };
  return state.d === true ? settle() : body.then(settle);
}

/**
 * `__datardoSync`: the value of a call made where nothing can wait. Reading anything of a promise there gives an
 * error that does not say why (`….forEach is not a function`): this one names the call and the place.
 */
export function checkSync(value: unknown, call: string, where: string): unknown {
  if (!isPromise(value)) {
    return value;
  }
  throw new Error(
    `${call} gives its result later, and ${where} cannot wait for it: move the call to a function or a method, which can.`,
  );
}

/**
 * `__datardoIterate`. For an array (a typed one too), and for the `forEach` of a `Map` or a `Set`, an object whose
 * `method` works as the language's while the function gives values; from the first promise it gives, the function is
 * called for one element after the other, each waited for, and the method gives a promise of its result. Anything else
 * is given back as it is: a cursor of the runtime waits for the function of its `map` by itself.
 */
export function iterate(target: unknown, method: string): unknown {
  if (target === null || typeof target !== 'object') {
    return target;
  }
  const native = (target as Readonly<Record<string, unknown>>)[method];
  if (typeof native !== 'function') {
    return target;
  }
  // By tag: in Node the script's objects come from another realm, which `instanceof` does not know.
  const tag = Object.prototype.toString.call(target);
  const typed = ArrayBuffer.isView(target) && tag !== '[object DataView]';
  const list = Array.isArray(target) || typed;
  if (!list && !(method === 'forEach' && (tag === '[object Map]' || tag === '[object Set]'))) {
    return target;
  }
  return {
    [method]: (...args: unknown[]): unknown => {
      const [given] = args;
      // The language's own error for what is not a function.
      if (typeof given !== 'function') {
        return (native as Callback).apply(target, args);
      }
      return list
        ? iterateList(target as unknown[], method, args, typed)
        : eachEntry(target as Map<unknown, unknown>, given as Callback, args[1]);
    },
  };
}

/** `forEach` of a `Map` or a `Set`. */
function eachEntry(target: Map<unknown, unknown>, given: Callback, thisArg: unknown): unknown {
  const entries = target.entries();
  const rest = (): unknown => {
    for (let next = entries.next(); next.done !== true; next = entries.next()) {
      const [key, value] = next.value;
      const returned = given.call(thisArg, value, key, target);
      if (isPromise(returned)) {
        return returned.then(rest);
      }
    }
    return undefined;
  };
  return rest();
}

/** How {@link loop} goes over the indexes of an array. */
interface Walk {
  readonly from: number;
  readonly length: number;
  readonly step: number;
  /** The indexes passed over: the holes of the array. */
  readonly skip: (index: number) => boolean;
  /** Calls the function for an index. */
  readonly visit: (index: number) => unknown;
  /** Takes what the function gave, and says when to stop. */
  readonly take: (value: unknown, index: number) => boolean;
  readonly result: () => unknown;
}

/**
 * Calls `visit` for the indexes from `from` by `step`, giving each value to `take`, which says when to stop; then
 * `result()`. From the first promise that `visit` gives, the rest runs waiting for each.
 */
function loop(walk: Walk): unknown {
  const { length, step, skip, visit, take, result } = walk;
  let index = walk.from;
  const inside = (): boolean => index >= 0 && index < length;
  for (; inside(); index += step) {
    if (skip(index)) {
      continue;
    }
    const value = visit(index);
    if (isPromise(value)) {
      return (async (): Promise<unknown> => {
        if (take(await value, index)) {
          return result();
        }
        for (index += step; inside(); index += step) {
          if (!skip(index) && take(await visit(index), index)) {
            break;
          }
        }
        return result();
      })();
    }
    if (take(value, index)) {
      break;
    }
  }
  return result();
}

/** An iteration method of an array, as the language defines it. */
function iterateList(list: unknown[], method: string, args: readonly unknown[], typed: boolean): unknown {
  const [given, ...rest] = args as [Callback, ...unknown[]];
  const length = list.length;
  const call = (index: number): unknown => given.call(rest[0], list[index], index, list);
  const walk = { from: 0, length, step: 1, skip: (index: number) => !(index in list), visit: call };
  // The result is an array of the script's realm, as the method's own; a typed array is made at the end.
  const out: unknown[] = typed ? [] : list.slice(0, 0);
  const made = (): unknown => (typed ? new (list.constructor as new (values: unknown[]) => unknown)(out) : out);
  switch (method) {
    case 'forEach':
      return loop({ ...walk, take: never, result: () => undefined });
    case 'map':
      // The holes of the array stay holes.
      out.length = length;
      return loop({ ...walk, take: (value, index) => ((out[index] = value), false), result: made });
    case 'filter':
      return loop({ ...walk, take: (value, index) => (value ? out.push(list[index]) : 0, false), result: made });
    case 'flatMap':
      return loop({
        ...walk,
        take: (value) => (Array.isArray(value) ? out.push(...(value as unknown[])) : out.push(value), false),
        result: () => out,
      });
    case 'some':
    case 'every':
      return someOrEvery(walk, method === 'some');
    case 'find':
    case 'findIndex':
    case 'findLast':
    case 'findLastIndex':
      return found(list, method, { ...walk, skip: never });
    default:
      return reduced(list, method === 'reduce', given, rest);
  }
}

/** `some` stops at the first true value, `every` at the first false one. */
function someOrEvery(walk: Omit<Walk, 'take' | 'result'>, some: boolean): unknown {
  let stopped = false;
  return loop({
    ...walk,
    take: (value) => (stopped = Boolean(value) === some),
    result: () => stopped === some,
  });
}

/** `find` and `findIndex` from the start, `findLast` and `findLastIndex` from the end. */
function found(list: readonly unknown[], method: string, walk: Omit<Walk, 'take' | 'result'>): unknown {
  let at = -1;
  const last = method.startsWith('findLast');
  const index = method.endsWith('Index');
  return loop({
    ...walk,
    from: last ? walk.length - 1 : 0,
    step: last ? -1 : 1,
    take: (value, each) => (value ? ((at = each), true) : false),
    result: () => (index ? at : at < 0 ? undefined : list[at]),
  });
}

/** `reduce` and `reduceRight`: without a start value, the first element there is. */
function reduced(list: unknown[], forward: boolean, given: Callback, rest: readonly unknown[]): unknown {
  const length = list.length;
  const step = forward ? 1 : -1;
  const hole = (index: number): boolean => !(index in list);
  let from = forward ? 0 : length - 1;
  let accumulated = rest[0];
  if (rest.length === 0) {
    while (from >= 0 && from < length && hole(from)) {
      from += step;
    }
    if (from < 0 || from >= length) {
      throw new TypeError('Reduce of empty array with no initial value');
    }
    accumulated = list[from];
    from += step;
  }
  return loop({
    from,
    length,
    step,
    skip: hole,
    visit: (index) => given.call(undefined, accumulated, list[index], index, list),
    take: (value) => ((accumulated = value), false),
    result: () => accumulated,
  });
}
