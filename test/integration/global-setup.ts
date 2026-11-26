/**
 * Starts the throwaway server once for the integration tests, and stops it at the end.
 */
import { startServers } from './servers';

export default async function setup(): Promise<() => Promise<void>> {
  const started = await startServers();
  process.env['DATARDO_TEST_SERVERS'] = JSON.stringify(started.servers);
  return started.stop;
}
