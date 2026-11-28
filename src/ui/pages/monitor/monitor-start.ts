/**
 * How a Monitor page tab starts a feature of the page through the bridge, on its connection, and what a start that
 * gave no result says.
 */
import type { IntentResult } from '../../../shared/bridge';
import type { Json } from '../../../shared/engine-request';
import type { ReadNeed } from '../../../shared/feature';
import { featureId, type ConnectionId, type Place } from '../../../shared/ids';

/** Starts a feature of the page on the tab's connection and waits for what it gives. */
export function startOn(
  state: { readonly connection: ConnectionId },
  feature: string,
  place: Place,
  args: Json,
): Promise<IntentResult> {
  return window.datardo.start({
    feature: featureId(feature),
    target: { kind: 'connection', connection: state.connection },
    place,
    args,
  });
}

/**
 * Starts a continuing read of a part from the toolbar (D84), with the Read and the arguments of its need, under `read`, the identifier of the tab's read of that
 * part: a newer start with it stops the older one, which gives `cancelled`. With `resume`, the core goes on with the
 * read it paused under that identifier.
 */
export function startReadOn(
  state: { readonly connection: ConnectionId },
  need: Pick<ReadNeed, 'read' | 'args'>,
  read: string,
  resume = false,
): Promise<IntentResult> {
  return window.datardo.start({
    feature: featureId(need.read),
    target: { kind: 'connection', connection: state.connection },
    place: 'toolbar',
    args: need.args,
    read,
    ...(resume ? { resume: true } : {}),
  });
}

/** The message of an intent that did not give a result. */
export function messageOf(result: IntentResult): string | undefined {
  return result.kind === 'failed' || result.kind === 'refused' ? result.message : undefined;
}

/** What a Read gave, or `undefined` when it gave nothing (it failed, it was refused or cancelled). */
export function readOf(result: IntentResult): unknown {
  return result.kind === 'read' ? result.result : undefined;
}
