/**
 * Steps and plans for the unit tests of the runner's texts and dialogs.
 */
import type { ConnectionRequest } from '../../../src/shared/engine-request';
import { redisCommand } from '../../../src/shared/engine-request';
import { noDanger, type Danger, type EngineStep, type Plan } from '../../../src/shared/feature';
import { connectionId } from '../../../src/shared/ids';

/** A step that deletes a Redis key on the connection `local`. */
export function delStep(key: string, more: Partial<EngineStep> = {}): EngineStep {
  return {
    kind: 'engine',
    connection: connectionId('local'),
    request: redisCommand(0, 'DEL', key),
    writes: true,
    text: `DEL ${key}`,
    ...more,
  };
}

/** A plan of these steps, with no danger unless one is given. */
export function planOf(title: string, steps: Plan['steps'], danger: Danger = noDanger): Plan {
  return { title, steps, danger, undo: { cannot: 'Nothing is kept.' }, publishes: false, after: [] };
}

/** The key a request deletes. */
export function keyOf(request: ConnectionRequest): string {
  const inner = request.request;
  return inner.engine === 'redis' ? new TextDecoder().decode(inner.command[1]) : '';
}
