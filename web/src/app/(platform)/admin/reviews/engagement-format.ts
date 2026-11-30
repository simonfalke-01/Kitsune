import type { BadgeTone } from '@/components/ui';

const writeupStateLabels: Record<string, string> = {
  approved: 'Approved',
  changes_requested: 'Changes requested',
  draft: 'Draft',
  published: 'Published',
  submitted: 'Submitted'
};

/** Only unsettled states earn a badge; settled states render as plain text. */
const writeupExceptionTones: Record<string, BadgeTone> = {
  changes_requested: 'warning',
  submitted: 'info'
};

export function formatEngagementTimestamp(value: string): string {
  return `${new Intl.DateTimeFormat('en', {
    dateStyle: 'medium',
    timeStyle: 'short',
    timeZone: 'UTC'
  }).format(new Date(value))} UTC`;
}

export function writeupStateLabelFor(state: string): string {
  return writeupStateLabels[state] ?? state;
}

export function writeupStateToneFor(state: string): BadgeTone | null {
  return writeupExceptionTones[state] ?? null;
}
