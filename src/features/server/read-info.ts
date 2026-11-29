/**
 * Feature: server.read-info
 *
 * What the server reports about itself (`INFO`, or `INFO replication` for that one section), as named values the
 * Overview and the Replication sections show. Every value is kept as text and read as a number only where a card says
 * so; fields and sections that are not known are kept, for the inspector island.
 */
import { numberOfText, type NamedValue } from './types';

/** A section of `INFO`, `# Memory`, with its fields in the order the server wrote them. */
export interface InfoSection {
  readonly name: string;
  readonly fields: readonly NamedValue[];
}

/** A line of `# Keyspace`: `db0:keys=1204,expires=310,avg_ttl=86400000`. A number the line lacks is missing. */
export interface KeyspaceDatabase {
  readonly database: number;
  /** As the server names it: `db0`. */
  readonly name: string;
  readonly keys?: number;
  readonly expires?: number;
  readonly averageTtlMs?: number;
  /** Every pair of the line, `subexpiry` and those not known included. */
  readonly pairs: readonly NamedValue[];
}

/** A line `slave0:ip=10.0.0.6,port=6379,state=online,offset=1234,lag=0` of `# Replication`: a replica. */
export interface ReplicaLine {
  /** As the server names it: `slave0`. */
  readonly name: string;
  readonly ip?: string;
  readonly port?: string;
  readonly state?: string;
  readonly offset?: number;
  readonly lag?: number;
  readonly pairs: readonly NamedValue[];
}

/** What `INFO` gave: its sections, the databases of `# Keyspace` and the replicas of `# Replication`. */
export interface InfoReport {
  readonly sections: readonly InfoSection[];
  readonly databases: readonly KeyspaceDatabase[];
  readonly replicas: readonly ReplicaLine[];
}

/** The value of a field, from the last section that has it; `undefined` when no section does. */
export function infoField(report: InfoReport, name: string): string | undefined {
  for (const section of report.sections.toReversed()) {
    const found = section.fields.findLast(([each]) => each === name);
    if (found !== undefined) {
      return found[1];
    }
  }
  return undefined;
}

/** The value of a field read as a number; `undefined` when it is missing or is not a number (shown as `—`). */
export function infoNumber(report: InfoReport, name: string): number | undefined {
  return numberOfText(infoField(report, name));
}

/** The fields of a section, for the inspector island; none when the server did not give it. */
export function sectionFields(report: InfoReport, name: string): readonly NamedValue[] {
  return report.sections.filter((section) => section.name === name).flatMap((section) => section.fields);
}
