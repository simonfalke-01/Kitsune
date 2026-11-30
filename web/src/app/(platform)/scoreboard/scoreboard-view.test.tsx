import { fireEvent, render, screen, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { ScoreboardView } from './scoreboard-view';

const replaceMock = vi.fn();

vi.mock('next/navigation', () => ({
  usePathname: () => '/scoreboard',
  useRouter: () => ({
    refresh: vi.fn(),
    replace: replaceMock
  }),
  useSearchParams: () => new URLSearchParams(urlSearch)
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
  ScoreHistoryChart: () => <div data-testid="score-history" />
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
        solves: 2
      },
      {
        competitor_id: 'rival-user',
        competitor_kind: 'user',
        name: 'Shrine',
        rank: 2,
        reached_at: '2026-01-01T00:05:00Z',
        score: 150,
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
    replaceMock.mockClear();
  });

  it('pins the current participant row inside the ranking scroll owner', () => {
    renderView();

    const selfRow = screen.getByRole('row', { name: /Foxden/ });
    expect(within(selfRow).getByText('You')).toBeVisible();
    expect(selfRow).toHaveClass('bg-accent-subtle');

    const selfCells = within(selfRow).getAllByRole('gridcell');
    for (const cell of selfCells) {
      expect(cell).toHaveClass('sticky', 'top-0', 'bottom-0', 'z-sticky');
    }
  });

  it('keeps other rows in their natural position without pin styling', () => {
    renderView();

    const rivalRow = screen.getByRole('row', { name: /Shrine/ });
    expect(within(rivalRow).queryByText('You')).toBeNull();
    const rivalCells = within(rivalRow).getAllByRole('gridcell');
    for (const cell of rivalCells) {
      expect(cell).not.toHaveClass('sticky');
    }
  });

  it('shows rank as plain text and never duplicates the pinned row', () => {
    renderView();

    expect(screen.getByText('#1')).toBeVisible();
    expect(screen.getByText('#2')).toBeVisible();
    expect(screen.queryByRole('badge', { name: '#1' })).toBeNull();
    expect(screen.queryByText('Your standing')).toBeNull();
  });

  it('switches to the matrix view and records it in the URL', () => {
    renderView();

    fireEvent.click(screen.getByRole('tab', { name: 'Matrix' }));

    const matrix = screen.getByRole('grid', { name: 'Solve matrix' });
    expect(within(matrix).getByText('Cookie Jar')).toBeVisible();
    expect(within(matrix).getByText('Prime Suspect')).toBeVisible();
    expect(within(matrix).getAllByRole('row')).toHaveLength(3);
    expect(replaceMock).toHaveBeenCalledWith('/scoreboard?view=matrix', { scroll: false });
  });

  it('restores the matrix view from the URL without a default rankings table', () => {
    urlSearch = 'view=matrix';
    renderView();

    expect(screen.getByRole('grid', { name: 'Solve matrix' })).toBeVisible();
    expect(screen.queryByRole('grid', { name: 'Ranked scoreboard' })).toBeNull();
    expect(screen.getByRole('tab', { name: 'Matrix' })).toHaveAttribute('aria-selected', 'true');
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
              solves: 2
            },
            {
              competitor_id: 'aster-user',
              competitor_kind: 'user',
              name: 'Aster Forge',
              rank: 3,
              reached_at: '2026-01-01T00:15:00Z',
              score: 100,
              solves: 1
            },
            {
              competitor_id: 'rival-user',
              competitor_kind: 'user',
              name: 'Shrine',
              rank: 2,
              reached_at: '2026-01-01T00:05:00Z',
              score: 300,
              solves: 1
            }
          ]
        }}
      />
    );

    const rankedGrid = screen.getByRole('grid', { name: 'Ranked scoreboard' });
    const dataRows = within(rankedGrid).getAllByRole('row').slice(1);

    expect(dataRows).toHaveLength(3);
    expect(dataRows[0]).toHaveTextContent('Aster Forge');
    expect(dataRows[0]).toHaveTextContent('#3');
    expect(dataRows[2]).toHaveTextContent('Shrine');
  });
});
