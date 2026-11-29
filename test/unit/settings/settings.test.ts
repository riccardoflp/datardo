import { describe, expect, it } from 'vitest';
import { settingGroups, view as pageView } from '../../../src/features/settings/page';
import { settingsSchema } from '../../../src/features/settings/read';
import { isOffered } from '../../../src/features/settings/reset';
import { settingProblem } from '../../../src/features/settings/validate';
import type { SettingsState } from '../../../src/shared/state/settings';

describe('settings.validate', () => {
  it('says what a number outside its bounds should be', () => {
    expect(settingProblem(settingsSchema, 'datardo.window.zoom', '250')).toBe('Enter a whole number from 50 to 200.');
    expect(settingProblem(settingsSchema, 'datardo.undo.maxDays', '1.5')).toBe('Enter a whole number, 0 or more.');
    expect(settingProblem(settingsSchema, 'datardo.mcp.port', '80')).toBe('Enter a port from 1024 to 65535.');
    expect(settingProblem(settingsSchema, 'datardo.window.zoom', '110')).toBeUndefined();
  });

  it('accepts a separator that is not empty and holds no character of a pattern', () => {
    expect(settingProblem(settingsSchema, 'datardo.key.separator', '')).toBe("This can't be empty.");
    expect(settingProblem(settingsSchema, 'datardo.key.separator', '*')).toBe(
      "The separator can't contain *, ?, [, ] or \\.",
    );
    expect(settingProblem(settingsSchema, 'datardo.key.separator', '::')).toBeUndefined();
  });
});

describe('settings.reset', () => {
  it('is not offered when every setting is at its default', () => {
    expect(isOffered({ stored: {}, writable: true })).toBe(false);
    expect(isOffered({ stored: { 'datardo.undo.maxDays': 14 }, writable: true })).toBe(true);
  });
});

describe('settings.page', () => {
  const settings: SettingsState = { stored: {}, writable: true };

  it('lists every setting under its group, in the order of the page, with its default', () => {
    const page = pageView({ settings, filter: '' });
    expect(page.groupList).toEqual([...settingGroups]);
    const rows = page.groups.flatMap((group) => group.rows);
    expect(rows.map((row) => row.name).sort()).toEqual(Object.keys(settingsSchema.properties).sort());
    for (const row of rows) {
      expect(row.value).toBe(settingsSchema.properties[row.name]?.default);
      expect(row.changed).toBe(false);
    }
  });

  it('leaves Days to keep of Undo history for the filter "undo days"', () => {
    const page = pageView({ settings, filter: 'undo days' });
    expect(page.groups).toHaveLength(1);
    expect(page.groups[0]?.title).toBe('Undo history');
    expect(page.groups[0]?.rows.map((row) => row.title)).toEqual(['Days to keep']);
  });

  it('says no setting matches a filter that leaves nothing', () => {
    expect(pageView({ settings, filter: 'nothing like it' }).empty).toBe('No setting matches "nothing like it".');
  });

  it('marks a setting that differs from its default', () => {
    const page = pageView({ settings: { stored: { 'datardo.undo.maxDays': 14 }, writable: true }, filter: '' });
    const rows = page.groups.flatMap((group) => group.rows);
    expect(rows.find((row) => row.name === 'datardo.undo.maxDays')).toMatchObject({ changed: true, value: 14 });
    expect(rows.filter((row) => row.changed)).toHaveLength(1);
    expect(page.canResetAll).toBe(true);
  });

  it('disables the controls when settings.json was written by a newer version', () => {
    const page = pageView({ settings: { stored: {}, writable: false }, filter: '' });
    expect(page.disabled).toBe(true);
    expect(page.newerVersion).toBe(
      'These settings were written by a newer version of Datardo. Changes are not saved until Datardo is updated.',
    );
  });

  it('gives each control its kind', () => {
    const rows = pageView({ settings, filter: '' }).groups.flatMap((group) => group.rows);
    const control = (name: string): string | undefined => rows.find((row) => row.name === name)?.control;
    expect(control('datardo.undo.enabled')).toBe('switch');
    expect(control('datardo.undo.maxDays')).toBe('number');
    expect(control('datardo.window.theme')).toBe('menu');
    expect(control('datardo.key.separator')).toBe('text');
  });
});
