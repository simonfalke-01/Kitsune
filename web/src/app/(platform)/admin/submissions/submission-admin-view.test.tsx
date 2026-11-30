import { fireEvent, render, screen, within } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { SubmissionAdminView } from './submission-admin-view';
import type { AuditEntry, AuditPage } from '@/lib/api/client';

vi.mock('next/navigation', () => ({
  useSearchParams: () => new URLSearchParams()
}));

vi.mock('../../../event-context', () => ({
  useEvent: () => ({
    challenges: [
      {
        id: 'challenge-1',
        name: 'Shrine gate',
        category: 'Web',
        state: 'published'
      }
    ],
    events: [
      {
        id: 'event-1',
        name: 'Foxden Invitational',
        state: 'live'
      }
    ],
    selectedEvent: {
      id: 'event-1',
      name: 'Foxden Invitational',
      state: 'live'
    }
  })
}));

vi.mock('../../../session-context', () => ({
  useSession: () => ({
    can: () => true
  })
}));

function entry(overrides: Partial<AuditEntry> = {}): AuditEntry {
  return {
    id: '01a22b6d-ec20-71c2-8ab1-3e22d5c3a001',
    organization_id: '01a22b6d-ec20-71c2-8ab1-3e1ec08c3f00',
    event_id: 'event-1',
    actor_id: null,
    action: 'submission.received',
    resource_type: 'submission',
    resource_id: '01a22b6d-ec20-71c2-8ab1-3e22d5c3a002',
    metadata: {
      data: {
        accepted: true,
        challenge_id: 'challenge-1',
        competitor: { id: '01a22b6d-ec20-71c2-8ab1-3e22d5c3a003', kind: 'team' },
        outcome: 'correct'
      }
    },
    correlation_id: '01a22b6d-ec20-71c2-8ab1-3e22d5c3a004',
    occurred_at: '2026-11-30T07:05:00Z',
    ...overrides
  };
}

function page(entries: AuditEntry[]): AuditPage {
  return {
    entries,
    next_cursor: null
  };
}

describe('SubmissionAdminView', () => {
  it('resolves challenge names and competitor links from the event context', () => {
    render(<SubmissionAdminView initialError={null} initialPage={page([entry()])} />);

    const row = screen.getByRole('row', { name: /Shrine gate/ });
    expect(within(row).getByText('correct')).toBeVisible();
    const competitor = within(row).getByRole('link');
    expect(competitor).toHaveAttribute('href', expect.stringContaining('3a003'));
  });

  it('narrows the audit table with the search filter', () => {
    const incorrect = entry({
      id: '01a22b6d-ec20-71c2-8ab1-3e22d5c3a011',
      resource_id: '01a22b6d-ec20-71c2-8ab1-3e22d5c3a012',
      metadata: {
        data: {
          accepted: false,
          challenge_id: 'challenge-1',
          competitor: { id: '01a22b6d-ec20-71c2-8ab1-3e22d5c3a013', kind: 'user' },
          outcome: 'incorrect'
        }
      }
    });

    render(<SubmissionAdminView initialError={null} initialPage={page([entry(), incorrect])} />);

    expect(screen.getAllByRole('row').length).toBe(3);

    fireEvent.change(screen.getByRole('searchbox', { name: 'Find submission' }), {
      target: { value: 'incorrect' }
    });

    expect(screen.getAllByRole('row').length).toBe(2);
  });

  it('opens the details dialog for one submission', () => {
    render(<SubmissionAdminView initialError={null} initialPage={page([entry()])} />);

    fireEvent.click(screen.getByRole('button', { name: 'Inspect' }));

    const dialog = screen.getByRole('dialog');
    expect(within(dialog).getByText('Shrine gate submission')).toBeVisible();
    expect(within(dialog).getByText('Correlation')).toBeVisible();
  });

  it('shows the empty state when no submission matches', () => {
    render(<SubmissionAdminView initialError={null} initialPage={page([])} />);

    expect(screen.getByText('No submissions')).toBeVisible();
  });

  it('reports counts and the selected event as header facts', () => {
    render(<SubmissionAdminView initialError={null} initialPage={page([entry()])} />);

    expect(screen.getByText('Submissions')).toBeVisible();
    expect(screen.getByText('1 shown')).toBeVisible();
    expect(screen.getByText('Foxden Invitational')).toBeVisible();
  });

  it('renders routine results as plain text', () => {
    const recorded = entry({
      id: '01a22b6d-ec20-71c2-8ab1-3e22d5c3a021',
      resource_id: '01a22b6d-ec20-71c2-8ab1-3e22d5c3a022',
      metadata: {
        data: {
          accepted: null,
          challenge_id: 'challenge-1',
          competitor: { id: '01a22b6d-ec20-71c2-8ab1-3e22d5c3a023', kind: 'user' },
          outcome: 'recorded'
        }
      }
    });

    render(<SubmissionAdminView initialError={null} initialPage={page([recorded])} />);

    const row = screen.getByRole('row', { name: /Shrine gate/ });
    const result = within(row).getByText('recorded');
    expect(result).toBeVisible();
    expect(result.tagName).toBe('TD');
  });
});
