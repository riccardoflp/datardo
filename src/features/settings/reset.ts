/**
 * Feature: settings.reset
 *
 * Puts a setting back to its default, or all of them after a confirmation that lists the values that are lost.
 * Connections, pins, saved queries and the undo history are not touched: they are not settings.
 */
import type { SettingsState } from '../../shared/state/settings';
import { settingsSchema } from './read';
import type { SettingsSchema } from './types';

/** The declared settings that are stored, in the order of the schema: those **Reset all settings…** puts back. */
export function changedSettings(schema: SettingsSchema, settings: SettingsState): readonly string[] {
  return Object.keys(schema.properties).filter((name) => name in settings.stored);
}

/** Whether **Reset all settings…** is offered: at least one setting is not at its default. */
export function isOffered(settings: SettingsState): boolean {
  return changedSettings(settingsSchema, settings).length > 0;
}
