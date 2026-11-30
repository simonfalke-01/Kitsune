import { fireEvent, render, screen, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { SessionProvider } from '@/app/session-context';
import { TeamAdminView } from './team-admin-view';
import type { Session, TeamSummary } from '@/lib/api/client';

const fixtures = vi.hoisted(() => {
  const session: Session = {
    csrf_token: 'csrf-token',
    expires_at: '2026-12-31T00:00:00Z',
    permissions: ['team_manage'],
    user: {
      display_name: 'Visual Kit',
      email: 'visual.kit@kitsune.test',
      email_verified: true,
      id: 'user-1',
      organization_id: 'org-1'
    }
  };

  const foxden: TeamSummary = {
    created_at: '2026-11-01T00:00:00Z',
    id: 'team-1',
    members: [
      {
        captain: true,
        display_name: 'Kitsune Owner',
        joined_at: '2026-11-20T07:50:20Z',
        user_id: 'user-2'
      },
      {
        captain: false,
        display_name: 'Visual Kit',
        joined_at: '2026-11-30T13:09:00Z',
        user_id: 'user-1'
      }
    ],
    name: 'Foxden'
  };

  const kagerou: TeamSummary = {
    created_at: '2026-11-02T00:00:00Z',
    id: 'team-2',
    members: [],
    name: 'Kagerou'
  };

  return { kagerou, foxden, session, teams: [foxden, kagerou] };
});

const { session, teams } = fixtures;

vi.mock('@/lib/api/client', () => ({
  api: {
    GET: vi.fn().mockResolvedValue({ data: fixtures.teams }),
    POST: vi.fn().mockResolvedValue({ data: null })
  },
  errorMessage: (_error: unknown, fallback: string) => fallback
}));

function renderView(permissions: string[] = session.permissions) {
  const sessionWithPermissions: Session = {
    ...session,
    permissions
  };

  return render(
    <SessionProvider initialSession={sessionWithPermissions}>
      <TeamAdminView initialError={null} initialTeams={teams} />
    </SessionProvider>
  );
}

beforeEach(() => {
  vi.clearAllMocks();
});

describe('TeamAdminView', () => {
  it('blocks accounts without the team_manage permission', () => {
    renderView([]);

    expect(screen.getByText('Team administration is unavailable for this account.')).toBeVisible();
  });

  it('lists teams with profile links and a live count', () => {
    renderView();

    expect(screen.getByText('2 teams')).toBeVisible();
    expect(screen.getByRole('link', { name: 'Foxden' })).toHaveAttribute(
      'href',
      '/competitors/team/team-1'
    );
    expect(screen.getByRole('link', { name: 'Kitsune Owner' })).toHaveAttribute(
      'href',
      '/competitors/user/user-2'
    );
    expect(screen.getByText('No captain')).toBeVisible();
  });

  it('narrows the inventory by team or member name', () => {
    renderView();

    fireEvent.change(screen.getByLabelText('Find team'), {
      target: { value: 'kagerou' }
    });

    expect(screen.getByText('1 of 2')).toBeVisible();

    fireEvent.change(screen.getByLabelText('Find team'), {
      target: { value: 'visual kit' }
    });

    expect(screen.getByText('1 of 2')).toBeVisible();
    expect(screen.getByRole('row', { name: /Foxden/ })).toBeVisible();
  });

  it('offers a submission deep link scoped to the team', () => {
    renderView();

    const row = screen.getByRole('row', { name: /Foxden/ });
    const link = within(row).getByRole('link', { name: 'Submissions' });

    expect(link).toHaveAttribute('href', '/admin/submissions?kind=team&search=team-1');
  });

  it('offers transfer only for a populated roster', () => {
    renderView();

    const emptyRow = screen.getByRole('row', { name: /Kagerou/ });
    // An empty roster has nobody to move, so the action is absent rather than disabled.
    expect(within(emptyRow).queryByRole('button', { name: 'Transfer' })).toBeNull();

    const foxdenRow = screen.getByRole('row', { name: /Foxden/ });
    fireEvent.click(within(foxdenRow).getByRole('button', { name: 'Transfer' }));

    expect(screen.getByRole('dialog', { name: 'Transfer team member' })).toBeVisible();
  });

  it('opens a merge confirmation with a surviving team choice', () => {
    renderView();

    const foxdenRow = screen.getByRole('row', { name: /Foxden/ });
    fireEvent.click(within(foxdenRow).getByRole('button', { name: 'Merge' }));

    const dialog = screen.getByRole('alertdialog', { name: 'Merge this team?' });
    expect(dialog).toBeVisible();
    expect(dialog).toHaveTextContent('Kagerou (0)');
    expect(
      within(dialog).getByText('Kagerou will contain both rosters and retain the merged history.')
    ).toBeVisible();
    expect(within(dialog).getByRole('button', { name: 'Merge team' })).toBeVisible();
    expect(within(dialog).getByRole('button', { name: 'Keep teams' })).toBeVisible();
  });
});
