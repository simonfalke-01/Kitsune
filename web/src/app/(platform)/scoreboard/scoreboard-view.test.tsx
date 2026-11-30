import { render, screen, within } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { ScoreboardView } from './scoreboard-view';

vi.mock('next/navigation', () => ({
  usePathname: () => '/scoreboard',
  useRouter: () => ({
    refresh: vi.fn(),
    replace: vi.fn()
  }),
  useSearchParams: () => new URLSearchParams()
}));

vi.mock('../../event-context', () => ({
  useEvent: () => ({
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
});
