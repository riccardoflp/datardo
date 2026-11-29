/**
 * Namespaces as the Monitor page and the Index advisor write them: `shop.orders`, the collection `orders` of `shop`.
 */

/** `shop.orders`, as the cards write a namespace. */
export function namespaceOf(database: string, collection: string): string {
  return `${database}.${collection}`;
}

/** A namespace split at its first dot: `shop.orders.archive` is the collection `orders.archive` of `shop`. */
export function splitNamespace(namespace: string): { readonly database: string; readonly collection: string } {
  const dot = namespace.indexOf('.');
  return dot < 0
    ? { database: namespace, collection: '' }
    : { database: namespace.slice(0, dot), collection: namespace.slice(dot + 1) };
}
