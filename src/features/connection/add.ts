/**
 * Feature: connection.add — starts a new connection: asks which engine it is for, and opens the connection form for
 * that engine.
 */
import type { ConnectionForm } from '../../shared/connection';
import type { EngineName } from '../../shared/engine-request';

/** The page of the app that is the connection form. */
export const formPage = 'connection-form';

/** The TLS section of a new connection: off and empty. */
export const emptyTls: ConnectionForm['tls'] = {
  on: false,
  caFile: '',
  certificateKeyFile: '',
  keyPassword: '',
  allowInvalidCertificates: false,
  allowInvalidHostnames: false,
};

/** The SSH section of a new connection: off, port 22, password authentication. */
export const emptySsh: ConnectionForm['ssh'] = {
  on: false,
  host: '',
  port: '22',
  username: '',
  authentication: 'password',
  password: '',
  privateKeyFile: '',
  passphrase: '',
};

/** The form of a new connection of an engine: `mongodb://localhost:27017`, or `localhost` and `6379` for Redis. */
export function newForm(engine: EngineName, folder = ''): ConnectionForm {
  return {
    engine,
    name: '',
    connectionString: engine === 'mongodb' ? 'mongodb://localhost:27017' : '',
    password: '',
    redisMode: 'fields',
    host: 'localhost',
    port: '6379',
    username: '',
    database: '0',
    folder,
    color: '',
    readOnly: false,
    queriesFolder: '',
    tls: emptyTls,
    ssh: emptySsh,
    oplog: { on: false, connection: '' },
  };
}
