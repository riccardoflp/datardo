/**
 * Feature: connection.test — tries what the form says, without saving it, and tells the server version and, for a
 * MongoDB connection linked to a Redis one, whether Redis answers.
 */
import type { FormField } from '../../shared/connection';

/** What the form shows after a test: success or failure, its text, and the field it marks. */
export interface TestResult {
  readonly ok: boolean;
  readonly text: string;
  readonly field?: FormField;
  readonly code?: string;
}
