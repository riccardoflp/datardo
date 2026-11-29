/**
 * What `tree.exclude-from-searches` is started on, as the menus of the tree and of a connection give it, and the plan
 * of its one app step, which writes the connection's entry of the saved connections (`tree.excluded`).
 */
import type { ConnectionView } from '../../../shared/connection';
import { exclusionOf, type ExclusionTarget } from '../excluded';
import { type NodeRef } from '../types';

/** A database, a collection or a view, or a bucket, as the arguments of the feature name it. */
export interface ExclusionNode {
  readonly database: string;
  readonly collection?: string;
  /** A view, which the step names `the view`. */
  readonly view?: true;
  readonly bucket?: string;
}

/** The node of the arguments of a node of the tree: a database, a collection, a view or a bucket; none otherwise. */
export function exclusionNodeOf(node: NodeRef): ExclusionNode | undefined {
  switch (node.kind) {
    case 'database':
      return { database: node.database };
    case 'collection':
      return {
        database: node.database,
        collection: node.name,
        ...(node.collectionKind === 'view' ? { view: true } : {}),
      };
    case 'bucket':
      return { database: node.database, bucket: node.name };
    case 'redis-database':
    case 'namespace':
    case 'empty-databases':
    case 'pin':
    case 'page':
    case 'heading':
      return undefined;
  }
}

/** What an exclusion is looked up for, for a node. */
export function targetOfExclusionNode(node: ExclusionNode): Exclude<ExclusionTarget, { kind: 'connection' }> {
  if (node.bucket !== undefined) {
    return { kind: 'bucket', database: node.database, bucket: node.bucket };
  }
  return node.collection === undefined
    ? { kind: 'database', database: node.database }
    : { kind: 'collection', database: node.database, collection: node.collection };
}

/** Whether a node has an entry of its own. */
export function isOwnExcluded(connection: ConnectionView, node: ExclusionNode): boolean {
  return exclusionOf(connection, targetOfExclusionNode(node)) === 'own';
}
