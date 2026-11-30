import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { ChallengeAdminView } from './challenge-admin-view';
import type { ChallengeSummary } from '@/lib/api/client';

const mocks = vi.hoisted(() => ({
  get: vi.fn(),
  refreshChallenges: vi.fn(),
  state: {
    challenges: [] as ChallengeSummary[],
    error: null as string | null,
    isLoading: false
  }
}));

vi.mock('../../../event-context', () => ({
  useEvent: () => ({
    challenges: mocks.state.challenges,
    error: mocks.state.error,
    isLoading: mocks.state.isLoading,
    refreshChallenges: mocks.refreshChallenges,
    selectedEvent: {
      id: 'event-a',
      name: 'Finals'
    }
  })
}));

vi.mock('../../../session-context', () => ({
  useSession: () => ({
    can: () => true,
    session: {
      csrf_token: 'csrf-token'
    }
  })
}));

vi.mock('@/lib/api/client', () => ({
  api: {
    GET: mocks.get,
    POST: vi.fn()
  },
  errorMessage: (_error: unknown, fallback: string) => fallback
}));

function challengeFixture(overrides: Partial<ChallengeSummary>): ChallengeSummary {
  return {
    category: 'Web',
    description: 'Inspect the proxy chain.',
    event_id: 'event-a',
    id: 'challenge-1',
    kind: { type: 'static_flag' },
    max_attempts: null,
    name: 'Header maze',
    position: 0,
    scoring: { kind: 'static', points: 100 },
    solved: false,
    state: 'published',
    survey: [],
    tags: ['web', 'proxy'],
    visibility: {
      division_ids: [],
      prerequisites: []
    },
    writeups_enabled: true,
    ...overrides
  };
}

const headerMaze = challengeFixture({});
const uploadRiddle = challengeFixture({
  category: 'Pwn',
  description: 'Pwn the service.',
  id: 'challenge-2',
  kind: { type: 'remote_service', connection: 'nc chal 1337' },
  max_attempts: 5,
  name: 'Upload riddle',
  position: 1,
  scoring: { initial: 500, kind: 'dynamic', minimum: 100, decay: 20 },
  state: 'draft',
  tags: []
});

describe('ChallengeAdminView', () => {
  beforeEach(() => {
    mocks.get.mockReset();
    mocks.refreshChallenges.mockReset();
    mocks.get.mockResolvedValue({ data: [] });
    mocks.state.challenges = [];
    mocks.state.error = null;
    mocks.state.isLoading = false;
  });

  it('renders the rail-titled header with event facts and no pending-action chrome', () => {
    mocks.state.challenges = [headerMaze, uploadRiddle];
    render(<ChallengeAdminView />);

    expect(screen.getByRole('heading', { level: 1, name: 'Challenges' })).toBeVisible();
    expect(screen.getByText('Finals')).toBeVisible();
    expect(screen.getByText('2 challenges')).toBeVisible();
    expect(screen.queryByText('Edit API pending')).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Edit' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Delete' })).not.toBeInTheDocument();
  });

  it('lists challenges in the table and shows the selected row detail beneath it', async () => {
    mocks.state.challenges = [headerMaze, uploadRiddle];
    render(<ChallengeAdminView />);

    const rows = screen.getAllByRole('row');
    expect(rows).toHaveLength(3);
    expect(screen.getByRole('columnheader', { name: 'Name' })).toBeVisible();
    expect(screen.getByRole('columnheader', { name: 'Points' })).toBeVisible();
    expect(screen.getAllByRole('link', { name: 'Player preview' })).toHaveLength(2);
    expect(screen.getAllByText('100 points')).toHaveLength(2);
    expect(screen.getByText('500 to 100')).toBeVisible();
    expect(screen.getByText('published')).toBeVisible();
    expect(screen.getByText('draft')).toBeVisible();

    expect(screen.getByRole('heading', { name: 'Header maze' })).toBeVisible();
    expect(screen.getByText('Inspect the proxy chain.')).toBeVisible();
    expect(screen.getByText('static_flag')).toBeVisible();
    expect(screen.getByText('web, proxy')).toBeVisible();

    const selectedRow = rows[2];
    if (!selectedRow) {
      throw new Error('The second challenge row was not rendered.');
    }
    fireEvent.click(selectedRow);

    await waitFor(() => {
      expect(screen.getByRole('heading', { name: 'Upload riddle' })).toBeVisible();
    });
    expect(screen.getByText('Pwn the service.')).toBeVisible();
    expect(screen.getByText('remote_service')).toBeVisible();
    expect(screen.getByText('5')).toBeVisible();
  });

  it('keeps the error state with a retry action', () => {
    mocks.state.error = 'Challenges could not be loaded.';
    render(<ChallengeAdminView />);

    expect(screen.getByText('Challenges could not be loaded.')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Retry' }));
    expect(mocks.refreshChallenges).toHaveBeenCalledTimes(1);
  });

  it('protects a dirty create draft before returning to inventory', async () => {
    render(<ChallengeAdminView />);

    fireEvent.click(screen.getByRole('button', { name: 'Create challenge' }));
    expect(screen.getByRole('heading', { name: 'Create challenge' })).toBeVisible();

    fireEvent.change(screen.getByLabelText('Challenge name'), {
      target: { value: 'Unsaved draft' }
    });
    fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));

    await waitFor(() => {
      expect(screen.getByText('Discard this draft?')).toBeVisible();
    });
    expect(screen.getByRole('heading', { name: 'Create challenge' })).toBeVisible();

    fireEvent.click(screen.getByRole('button', { name: 'Discard draft' }));
    expect(screen.getByText('No challenges')).toBeVisible();
    expect(screen.getByRole('button', { name: 'Create challenge' })).toBeVisible();
  });
});
