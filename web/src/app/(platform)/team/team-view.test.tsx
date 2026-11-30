import { render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { SessionProvider } from '@/app/session-context';
import { TeamView } from './team-view';
import type { ProfileStanding, Session, TeamSummary } from '@/lib/api/client';

const apiMocks = vi.hoisted(
  (): {
    eventFixture: { id: string; name: string; participation: string; team_size_limit: number };
    sessionFixture: Session;
    standing: ProfileStanding | null;
    standingFixture: ProfileStanding;
    teamFixture: TeamSummary;
    teams: TeamSummary[];
  } => {
    const sessionFixture = {
      csrf_token: 'csrf-token',
      expires_at: '2026-12-31T00:00:00Z',
      permissions: ['team_join', 'team_create'],
      user: {
        display_name: 'Visual Kit',
        email: 'visual.kit@kitsune.test',
        email_verified: true,
        id: 'user-2',
        organization_id: 'org-1'
      }
    };

    const teamFixture = {
      created_at: '2026-11-01T00:00:00Z',
      id: 'team-1',
      members: [
        {
          captain: true,
          display_name: 'Kitsune Owner',
          joined_at: '2026-11-20T07:50:20Z',
          user_id: 'user-1'
        },
        {
          captain: false,
          display_name: 'Visual Kit',
          joined_at: '2026-11-30T13:09:00Z',
          user_id: 'user-2'
        }
      ],
      name: 'Foxden'
    };

    const standingFixture = {
      rank: 1,
      reached_at: '2026-11-30T10:06:00Z',
      score: 3400,
      solves: 12
    };

    const eventFixture = {
      id: 'event-1',
      name: 'Foxden Invitational',
      participation: 'team',
      team_size_limit: 4
    };

    return {
      eventFixture,
      sessionFixture,
      standing: standingFixture,
      standingFixture,
      teamFixture,
      teams: [teamFixture] as TeamSummary[]
    };
  }
);

const { eventFixture, sessionFixture, standingFixture, teamFixture } = apiMocks;

vi.mock('@/app/event-context', () => ({
  useEvent: () => ({
    selectedEvent: eventFixture
  })
}));

vi.mock('@/app/realtime-context', () => ({
  useRealtime: () => ({
    latest: null
  })
}));

vi.mock('@/lib/api/client', () => ({
  api: {
    GET: vi.fn((url: string) => {
      if (url.includes('competitors/')) {
        return Promise.resolve({ data: { standing: apiMocks.standing } });
      }

      if (url === '/api/v1/teams') {
        return Promise.resolve({ data: apiMocks.teams });
      }

      return Promise.resolve({ data: null });
    }),
    POST: vi.fn().mockResolvedValue({ data: null }),
    PUT: vi.fn().mockResolvedValue({ data: null }),
    DELETE: vi.fn().mockResolvedValue({ data: null })
  },
  errorMessage: (_error: unknown, fallback: string) => fallback
}));

function renderTeamView() {
  return render(
    <SessionProvider initialSession={sessionFixture}>
      <TeamView
        initialBrackets={[]}
        initialDivisions={[]}
        initialError={null}
        initialEventId="event-1"
        initialRegistration={null}
        initialTeams={[teamFixture]}
      />
    </SessionProvider>
  );
}

beforeEach(() => {
  apiMocks.standing = standingFixture;
  apiMocks.teams = [teamFixture];
});

describe('TeamView', () => {
  it('shows the team identity with an avatar and a link to the team profile', async () => {
    renderTeamView();

    const teamLink = await screen.findByRole('link', { name: /Foxden/ });
    expect(teamLink).toHaveAttribute('href', '/competitors/team/team-1');
    expect(screen.getByText('F')).toBeVisible();
    expect(screen.getAllByText('2 of 4 members').length).toBeGreaterThanOrEqual(1);
  });

  it('presents live standing in the competitor profile language', async () => {
    renderTeamView();

    expect(await screen.findByText('3,400')).toBeVisible();
    expect(screen.getByText('Rank')).toBeVisible();
    expect(screen.getByText('Score')).toBeVisible();
    expect(screen.getByText('Solves')).toBeVisible();
    expect(screen.getByText('Reached Nov 30, 2026, 10:06 AM UTC')).toBeVisible();
  });

  it('keeps the roster aligned with the profile roster columns', async () => {
    renderTeamView();

    expect(await screen.findByText('Joined')).toBeVisible();
    expect(screen.getByText('Nov 20, 2026, 7:50 AM UTC')).toBeVisible();
    expect(screen.getByText('Nov 30, 2026, 1:09 PM UTC')).toBeVisible();
    expect(screen.getByRole('link', { name: 'Kitsune Owner' })).toHaveAttribute(
      'href',
      '/competitors/user/user-1'
    );
  });

  it('falls back to unranked values when the team has no standing', async () => {
    apiMocks.standing = null;

    renderTeamView();

    expect(await screen.findByText('Not ranked')).toBeVisible();
    expect(screen.getAllByText('Unavailable').length).toBeGreaterThanOrEqual(2);
  });

  it('surfaces a standing error instead of hiding the fetch failure', async () => {
    const { api } = await import('@/lib/api/client');
    vi.mocked(api.GET).mockImplementationOnce((url: string) =>
      url.includes('competitors/')
        ? Promise.reject(new Error('network down'))
        : Promise.resolve({ data: null })
    );

    renderTeamView();

    expect(await screen.findByText('Standing unavailable')).toBeVisible();
  });
});
