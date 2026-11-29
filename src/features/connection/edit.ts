/**
 * Feature: connection.edit — opens the connection form of a saved connection, to change anything about it.
 */
import type { ConnectionForm, ConnectionView } from '../../shared/connection';
import { emptySsh, emptyTls, newForm } from './add';
import { isRedisStringProblem, redisFromString } from './redis-string';

/** The saved connections by folder, then by name: the list **Which connection?** offers. */
export function byFolder(saved: readonly ConnectionView[]): readonly ConnectionView[] {
  return [...saved].sort(
    (a, b) =>
      (a.folder ?? '').localeCompare(b.folder ?? '') || a.name.localeCompare(b.name) || a.id.localeCompare(b.id),
  );
}

function redisFieldsOf(saved: ConnectionView): Partial<ConnectionForm> {
  const read = redisFromString(saved.address ?? '');
  if (isRedisStringProblem(read)) {
    return { connectionString: saved.address ?? '', redisMode: 'connection-string' };
  }
  return {
    connectionString: saved.address ?? '',
    host: read.host,
    port: String(read.port),
    username: read.username,
    database: String(read.database),
  };
}

/** The form of a saved connection, with its saved values and every secret field empty. */
export function savedForm(saved: ConnectionView): ConnectionForm {
  const tls = saved.tls;
  const ssh = saved.ssh;
  return {
    ...newForm(saved.engine, saved.folder ?? ''),
    name: saved.name,
    ...(saved.engine === 'mongodb' ? { connectionString: saved.address ?? '' } : redisFieldsOf(saved)),
    color: saved.color ?? '',
    readOnly: saved.readOnly,
    queriesFolder: saved.queriesFolder ?? '',
    tls:
      tls === undefined
        ? emptyTls
        : {
            ...emptyTls,
            on: true,
            caFile: tls.caFile ?? '',
            certificateKeyFile: tls.certificateKeyFile ?? '',
            allowInvalidCertificates: tls.allowInvalidCertificates === true,
            allowInvalidHostnames: tls.allowInvalidHostnames === true,
          },
    ssh:
      ssh === undefined
        ? emptySsh
        : { ...emptySsh, on: true, ...ssh, port: String(ssh.port), privateKeyFile: ssh.privateKeyFile ?? '' },
    oplog: {
      on: saved.publishesTo !== undefined,
      connection: saved.publishesTo ?? '',
      ...(saved.oplog === undefined ? {} : { settings: saved.oplog }),
    },
  };
}
