import { fireEvent, render, screen, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { ScoreboardView } from './scoreboard-view';

vi.mock('next/navigation', () => ({
  usePathname: () => '/scoreboard',
  useSearchParams: () => new URLSearchParams(urlSearch)
}));

vi.mock('../../event-standing-context', () => ({
  useEventStanding: () => ({ self: { id: 'self-user', kind: 'user', name: 'Foxden' } })
}));

let urlSearch = '';

vi.mock('../../event-context', () => ({
  useEvent: () => ({
    challenges: [
      {
        category: 'Web',
        description: 'One signed cookie carries more authority than the application intended.',
        event_id: 'event',
        id: 'challenge-web',
        kind: { type: 'static_flag' },
        max_attempts: null,
        name: 'Cookie Jar',
        position: 0,
        scoring: { kind: 'static', points: 150 },
        solved: false,
        state: 'published',
        survey: [],
        tags: [],
        visibility: {
          division_ids: [],
          prerequisites: [],
          visible_from: null,
          visible_until: null
        },
        writeups_enabled: false
      },
      {
        category: 'Crypto',
        description: 'A convenient prime generation shortcut leaves a factor within reach.',
        event_id: 'event',
        id: 'challenge-crypto',
        kind: { type: 'static_flag' },
        max_attempts: null,
        name: 'Prime Suspect',
        position: 1,
        scoring: { kind: 'static', points: 400 },
        solved: false,
        state: 'published',
        survey: [],
        tags: [],
        visibility: {
          division_ids: [],
          prerequisites: [],
          visible_from: null,
          visible_until: null
        },
        writeups_enabled: false
      }
    ],
    selectedEvent: {
      id: 'event',
      name: 'Foxden Invitational',
      participation: 'individual',
      starts_at: null,
      state: 'live'
    }
  })
}));

vi.mock('../../realtime-context', () => ({
  useRealtime: () => ({
    latest: null
  })
}));

vi.mock('../../session-context', () => ({
  useSession: () => ({
    can: () => false,
    session: {
      csrf_token: 'token',
      user: { id: 'self-user' }
    }
  })
}));

vi.mock('@/components/charts/score-history-chart', () => ({
  ScoreHistoryChart: () => <div data-testid="score-history" />,
  scoreHistoryWindows: [
    { duration: null, id: 'event', label: 'Full event' },
    { duration: 3_600_000, id: '1h', label: '1 hour' }
  ]
}));

vi.mock('@/components/charts/scoreboard-export', () => ({
  ScoreboardExport: () => null
}));

function history() {
  return {
    frozen: false,
    hidden: false,
    series: [
      {
        competitor_id: 'self-user',
        competitor_kind: 'user',
        name: 'Foxden',
        points: [
          { occurred_at: '2026-01-01T00:00:00Z', score: 100, sequence: 1 },
          { occurred_at: '2026-01-01T00:10:00Z', score: 300, sequence: 2 }
        ]
      },
      {
        competitor_id: 'rival-user',
        competitor_kind: 'user',
        name: 'Shrine',
        points: [{ occurred_at: '2026-01-01T00:05:00Z', score: 150, sequence: 1 }]
      }
    ]
  };
}

function scoreboard() {
  return {
    frozen: false,
    hidden: false,
    rows: [
      {
        competitor_id: 'self-user',
        competitor_kind: 'user',
        name: 'Foxden',
        rank: 1,
        reached_at: '2026-01-01T00:10:00Z',
        score: 300,
        solved_challenge_ids: ['challenge-web', 'challenge-crypto'],
        first_blood_ids: ['challenge-web'],
        second_blood_ids: [],
        third_blood_ids: [],
        solves: 2
      },
      {
        competitor_id: 'rival-user',
        competitor_kind: 'user',
        name: 'Shrine',
        rank: 2,
        reached_at: '2026-01-01T00:05:00Z',
        score: 150,
        solved_challenge_ids: ['challenge-web'],
        first_blood_ids: [],
        second_blood_ids: [],
        third_blood_ids: [],
        solves: 1
      }
    ]
  };
}

function renderView() {
  return render(
    <ScoreboardView
      initialDivisions={[]}
      initialError={null}
      initialEventId="event"
      initialHistory={history()}
      initialScoreboard={scoreboard()}
    />
  );
}

describe('ScoreboardView', () => {
  beforeEach(() => {
    urlSearch = '';
  });

  it('docks the current competitor row below the sticky header', () => {
    renderView();

    const selfRow = screen.getByRole('row', { name: /Foxden/ });
    expect(selfRow).toHaveClass('bg-accent-subtle');
    expect(within(selfRow).getByText('(you)', { exact: false })).toBeInTheDocument();

    for (const cell of within(selfRow).getAllByRole('gridcell')) {
      expect(cell).toHaveClass('sticky', 'bottom-0', 'z-sticky-header');
    }
  });

  it('keeps other rows in their natural position', () => {
    renderView();

    const rivalRow = screen.getByRole('row', { name: /Shrine/ });
    for (const cell of within(rivalRow).getAllByRole('gridcell')) {
      expect(cell).not.toHaveClass('bottom-0');
    }
  });

  it('marks the challenges each competitor actually solved', () => {
    renderView();

    const board = screen.getByRole('grid', { name: 'Scoreboard' });
    expect(within(board).getByText('Cookie Jar')).toBeInTheDocument();
    expect(within(board).getByText('Prime Suspect')).toBeInTheDocument();

    const selfRow = screen.getByRole('row', { name: /Foxden/ });
    expect(
      within(selfRow).getByRole('img', { name: 'First blood on Cookie Jar' })
    ).toBeInTheDocument();
    expect(within(selfRow).getByText('Solved Prime Suspect')).toBeInTheDocument();

    const rivalRow = screen.getByRole('row', { name: /Shrine/ });
    expect(within(rivalRow).getByText('Solved Cookie Jar')).toBeInTheDocument();
    expect(within(rivalRow).queryByText('Solved Prime Suspect')).toBeNull();
  });

  it('records search in the URL without a server navigation', () => {
    const replaceState = vi.spyOn(window.history, 'replaceState');
    renderView();

    fireEvent.change(screen.getAllByRole('searchbox', { name: 'Find competitor' })[0]!, {
      target: { value: 'shr' }
    });

    expect(replaceState).toHaveBeenLastCalledWith(null, '', '/scoreboard?search=shr');
    replaceState.mockRestore();
  });

  it('restores the ordering from the URL', () => {
    urlSearch = 'sort=name';
    render(
      <ScoreboardView
        initialDivisions={[]}
        initialError={null}
        initialEventId="event"
        initialHistory={history()}
        initialScoreboard={{
          frozen: false,
          hidden: false,
          rows: [
            {
              competitor_id: 'self-user',
              competitor_kind: 'user',
              name: 'Foxden',
              rank: 1,
              reached_at: '2026-01-01T00:10:00Z',
              score: 500,
              solved_challenge_ids: [],
              first_blood_ids: [],
              second_blood_ids: [],
              third_blood_ids: [],
              solves: 2
            },
            {
              competitor_id: 'aster-user',
              competitor_kind: 'user',
              name: 'Aster Forge',
              rank: 3,
              reached_at: '2026-01-01T00:15:00Z',
              score: 100,
              solved_challenge_ids: [],
              first_blood_ids: [],
              second_blood_ids: [],
              third_blood_ids: [],
              solves: 1
            },
            {
              competitor_id: 'rival-user',
              competitor_kind: 'user',
              name: 'Shrine',
              rank: 2,
              reached_at: '2026-01-01T00:05:00Z',
              score: 300,
              solved_challenge_ids: [],
              first_blood_ids: [],
              second_blood_ids: [],
              third_blood_ids: [],
              solves: 1
            }
          ]
        }}
      />
    );

    const board = screen.getByRole('grid', { name: 'Scoreboard' });
    const dataRows = within(board).getAllByRole('row').slice(1);

    expect(dataRows).toHaveLength(3);
    expect(dataRows[0]).toHaveTextContent('Aster Forge');
    expect(dataRows[2]).toHaveTextContent('Shrine');
  });
});
