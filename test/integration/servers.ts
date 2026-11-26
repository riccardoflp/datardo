/**
 * The throwaway server of the window's integration test (testing.md, "Throwaway servers"): a standalone mongod, which
 * `table.match` compares its answers with. The global setup starts it once and passes its address to the test through
 * the environment; a test reads it with {@link testServers}.
 */
import { MongoMemoryServer } from 'mongodb-memory-server-core';

/** The addresses the tests use. */
export interface TestServers {
  readonly mongoStandalone: string;
}

/** What the global setup started, so that it can stop it. */
export interface StartedServers {
  readonly servers: TestServers;
  readonly stop: () => Promise<void>;
}

/** Starts a standalone mongod, from the binary `MONGOMS_SYSTEM_BINARY` names when it is set. */
export async function startServers(): Promise<StartedServers> {
  const binary = process.env['MONGOMS_SYSTEM_BINARY'];
  const options = binary !== undefined && binary !== '' ? { binary: { systemBinary: binary } } : {};
  const standalone = await MongoMemoryServer.create(options);
  return {
    servers: { mongoStandalone: standalone.getUri() },
    stop: async () => {
      await standalone.stop();
    },
  };
}

/** The servers the global setup started, as a test sees them. */
export function testServers(): TestServers {
  const value = process.env['DATARDO_TEST_SERVERS'];
  if (value === undefined) {
    throw new Error('The integration tests run through their global setup: npm run test:integration.');
  }
  return JSON.parse(value) as TestServers;
}
