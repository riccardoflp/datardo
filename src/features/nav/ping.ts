/**
 * Feature: nav.ping
 *
 * How long the server of the current connection takes to answer, for the connection island and the status line. It
 * runs by itself while the current connection is connected: at once, then every 10 seconds, never while the window is
 * minimized or hidden, never on a connection that is not current. It is not work in progress and writes no Log line.
 */
import { text } from './text';
import { type NavInput, type SavedConnection } from './types';

/** From how many ms a latency is shown in the warning color (Datardo's choice). */
export const slowLatencyMs = 500;

/** A latency as the island and the status line write it: `<1 ms`, `4 ms`, `1.2 s`, or *no answer*. */
export function latencyText(milliseconds: number | undefined): string {
  if (milliseconds === undefined) {
    return text.ping.noAnswer;
  }
  if (milliseconds < 1) {
    return '<1 ms';
  }
  if (milliseconds < 1000) {
    return `${String(Math.round(milliseconds))} ms`;
  }
  return `${(milliseconds / 1000).toFixed(1)} s`;
}

/** Whether a latency is shown in the warning color. */
export function isSlow(milliseconds: number | undefined): boolean {
  return milliseconds !== undefined && milliseconds >= slowLatencyMs;
}

/** The latency of a connection, as last read, when it was read for it. */
export function latencyOf(input: NavInput, connection: SavedConnection): number | undefined {
  const latency = input.nav.latency;
  return latency?.connection === connection.id ? latency.milliseconds : undefined;
}
