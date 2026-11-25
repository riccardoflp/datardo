// Writes the JSON fixtures of the Rust tests of the scheduled tasks: node scripts/run-ts.mjs "$PWD" scripts/fixtures/task.ts core/features/tests/fixtures/task
// then: npx prettier --write core/features/tests/fixtures/task
/**
 * Writes the fixtures of the Rust port of `src/features/task` that depend on the local time zone, which the
 * TypeScript reads from the process: for a few zones (the IANA name set as `TZ`, and the POSIX rule the Rust is
 * given), the times `new Date(y, m, d, h, mi, s)` gives around each change of daylight saving and for fields out of
 * their range, the local fields of times around each change, and the runs, texts and names of `task.next-runs` and
 * `task.file-names`. The times are of 2024 to 2027: before, a zone may have had other rules than the one it has now,
 * which a POSIX rule does not hold.
 */
import { writeFileSync } from 'node:fs';
import { describeSchedule, nextRuns, previousRun, timeText, whenText } from '../../src/features/task/next-runs';
import { outputName } from '../../src/features/task/file-names';
import type { Schedule, ScheduledTask } from '../../src/features/task/types';

const out = process.argv[process.argv.length - 1] ?? '.';

const zones = [
  { name: 'Europe/Rome', rule: 'CET-1CEST,M3.5.0,M10.5.0/3' },
  { name: 'America/New_York', rule: 'EST5EDT,M3.2.0,M11.1.0' },
  { name: 'Australia/Sydney', rule: 'AEST-10AEDT,M10.1.0,M4.1.0/3' },
  { name: 'America/St_Johns', rule: 'NST3:30NDT,M3.2.0,M11.1.0' },
  { name: 'America/Santiago', rule: '<-04>4<-03>,M9.1.6/24,M4.1.6/24' },
  { name: 'Asia/Kolkata', rule: 'IST-5:30' },
  { name: 'UTC', rule: 'UTC0' },
] as const;

const hour = 3_600_000;

const schedules: readonly Schedule[] = [
  { kind: 'daily', time: '02:30' },
  { kind: 'daily', time: '0:00' },
  { kind: 'hours', every: 1, time: '00:30' },
  { kind: 'hours', every: 3, time: '01:00' },
  { kind: 'weekly', days: [0, 6], time: '23:30' },
];

const task = {
  pattern: '{name}_{date}_{time}-{weekday}-{YYYY}{MM}{DD}{HH}{mm}{ss}',
  format: 'archive',
  database: 'shop',
} as const satisfies Pick<ScheduledTask, 'pattern' | 'format' | 'database'>;

/** The local days of 2026 whose noon has another offset than the noon before. */
function changeDays(): readonly (readonly [number, number, number])[] {
  const found: (readonly [number, number, number])[] = [];
  for (let day = 0; day < 365; day += 1) {
    const noon = new Date(2026, 0, 1 + day, 12);
    const before = new Date(2026, 0, day, 12);
    if (noon.getTimezoneOffset() !== before.getTimezoneOffset()) {
      found.push([noon.getFullYear(), noon.getMonth(), noon.getDate()]);
    }
  }
  return found;
}

function fieldsOf(time: number): readonly number[] {
  const date = new Date(time);
  return [
    date.getFullYear(),
    date.getMonth(),
    date.getDate(),
    date.getHours(),
    date.getMinutes(),
    date.getSeconds(),
    date.getDay(),
  ];
}

const overflowing: readonly (readonly number[])[] = [
  [2026, 12, 1, 12, 0, 0],
  [2026, -1, 31, 12, 0, 0],
  [2026, 1, 0, 0, 0, 0],
  [2026, 1, 30, 0, 0, 0],
  [2026, 0, 1, 25, 61, 61],
  [2026, 0, 1, -1, -1, -1],
  [99, 0, 1, 0, 0, 0],
  [2024, 1, 29, 12, 0, 0],
];

const fixture = zones.map(({ name, rule }) => {
  process.env['TZ'] = name;
  const days = changeDays();
  const made = [
    ...days.flatMap(([year, month, date]) =>
      [-1, 0].flatMap((shift) =>
        Array.from({ length: 49 }, (_, half) => [year, month, date + shift, Math.floor(half / 2), (half % 2) * 30, 0]),
      ),
    ),
    ...overflowing,
  ].map((parts) => {
    const [year = 0, month = 0, date = 1, hours = 0, minutes = 0, seconds = 0] = parts;
    return { parts, time: new Date(year, month, date, hours, minutes, seconds).getTime() };
  });
  const instants = [
    ...days.flatMap(([year, month, date]) => {
      const noon = new Date(year, month, date, 12).getTime();
      return Array.from({ length: 73 }, (_, half) => noon - 30 * hour + half * 30 * 60_000);
    }),
    Date.UTC(2026, 5, 15, 12, 34, 56, 789),
    Date.UTC(2026, 11, 31, 23, 59, 59),
  ];
  const fields = instants.map((time) => ({ time, fields: fieldsOf(time) }));
  const starts = [
    ...days.map(([year, month, date]) => new Date(year, month, date - 2, 12).getTime()),
    Date.UTC(2026, 10, 11, 9),
  ];
  const runs = schedules.flatMap((schedule) =>
    starts.map((after) => {
      const next = nextRuns(schedule, after, 12);
      return {
        schedule,
        after,
        next,
        previous: previousRun(schedule, after) ?? null,
        when: next.map((at) => whenText(at, after)),
        times: next.map(timeText),
        described: describeSchedule(schedule),
      };
    }),
  );
  const names = instants
    .filter((_, index) => index % 7 === 0)
    .map((time) => ({ time, name: outputName(task, time, 'Local') }));
  return { name, rule, made, fields, runs, names };
});

writeFileSync(`${out}/local-time.json`, `${JSON.stringify({ zones: fixture })}\n`);
