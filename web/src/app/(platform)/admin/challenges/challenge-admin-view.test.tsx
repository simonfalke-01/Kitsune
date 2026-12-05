import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { ChallengeAdminView } from './challenge-admin-view';
import type { ChallengeSummary } from '@/lib/api/client';

const mocks = vi.hoisted(() => ({
  get: vi.fn(),
  post: vi.fn(),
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
      name: 'Finals',
      state: 'live'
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
    POST: mocks.post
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
    mocks.post.mockReset();
    mocks.refreshChallenges.mockReset();
    mocks.get.mockImplementation((path: string) => {
      if (path.endsWith('/instances')) return Promise.resolve({ data: { instances: [] } });
      if (path.endsWith('/runtime-stats')) return Promise.resolve({ data: { release_id: null } });
      return Promise.resolve({ data: [] });
    });
    mocks.state.challenges = [];
    mocks.state.error = null;
    mocks.state.isLoading = false;
  });

  it('shows Git validation results and retains the latest report when refresh fails', async () => {
    const commit = 'aa'.repeat(20);
    mocks.get
      .mockResolvedValueOnce({ data: [] })
      .mockResolvedValueOnce({
        data: [
          {
            branch: 'release/stable',
            changes: { added: ['paper-trail'], changed: [], removed: ['retired-puzzle'] },
            commit,
            id: 'git-validation-a',
            queued_at: '2026-12-02T02:45:00Z',
            status: 'validated'
          },
          {
            branch: 'release/stable',
            commit: 'bb'.repeat(20),
            id: 'git-validation-b',
            problem: 'event.yml:version: only manifest version 1 is supported',
            queued_at: '2026-12-02T02:40:00Z',
            status: 'failed'
          }
        ]
      })
      .mockRejectedValueOnce(new Error('offline'));
    render(<ChallengeAdminView />);

    expect(mocks.get).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Git validation' }));
    expect(await screen.findByText('No Git validations yet')).toBeVisible();
    expect(mocks.get).toHaveBeenCalledWith(
      '/api/v1/events/{event_id}/challenge-source/syncs',
      expect.objectContaining({ params: { path: { event_id: 'event-a' } } })
    );

    const panel = screen.getByRole('dialog', { name: 'Git validation' });
    fireEvent.click(within(panel).getByRole('button', { name: 'Refresh' }));
    expect(await within(panel).findByText(commit)).toBeVisible();
    expect(within(panel).getByText('paper-trail')).toBeVisible();
    expect(within(panel).getByText('retired-puzzle')).toBeVisible();
    expect(within(panel).getByText(/only manifest version 1 is supported/)).toBeVisible();

    fireEvent.click(within(panel).getByRole('button', { name: 'Refresh' }));
    expect(await within(panel).findByText('Validation history may be out of date')).toBeVisible();
    expect(within(panel).getByText(commit)).toBeVisible();
  });

  it('shows the event phase and authoring actions', () => {
    mocks.state.challenges = [headerMaze, uploadRiddle];
    render(<ChallengeAdminView />);

    expect(screen.getByRole('heading', { level: 1, name: 'Challenges' })).toBeVisible();
    expect(screen.getByText('Finals')).toBeVisible();
    expect(screen.getByText('Live')).toBeVisible();
    expect(screen.getByRole('button', { name: 'Import from Git' })).toBeVisible();
    expect(screen.queryByText('Edit API pending')).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Edit' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Delete' })).not.toBeInTheDocument();
  });

  it('keeps workload readiness visible when its challenge host stops checking in', async () => {
    mocks.state.challenges = [headerMaze];
    let availability = 'offline';
    mocks.get.mockImplementation((path: string) => {
      if (path.endsWith('/runtime-stats')) {
        return Promise.resolve({
          data: { release_id: 'release-a', instances: { ready: 1 }, pools: [] }
        });
      }
      if (path.endsWith('/instances')) {
        return Promise.resolve({
          data: {
            instances: [
              {
                id: 'instance-a',
                release_id: 'release-a',
                pool_id: 'compose',
                provider: 'docker',
                owner_name: 'Player one',
                state: 'ready',
                agent: { name: 'East challenge host', availability }
              }
            ]
          }
        });
      }
      return Promise.resolve({ data: [] });
    });
    render(<ChallengeAdminView />);
    const row = await screen.findByText('Player one');
    const instance = within(row.closest('li')!);
    expect(instance.getByText('Last known ready')).toBeVisible();
    expect(instance.getByText('East challenge host')).toBeVisible();
    expect(instance.getByText('Challenge host offline')).toBeVisible();
    availability = 'connected';
    fireEvent.click(screen.getByRole('button', { name: 'Refresh instances' }));
    await waitFor(() =>
      expect(screen.queryByText('Challenge host offline')).not.toBeInTheDocument()
    );
    expect(await screen.findByText('East challenge host')).toBeVisible();
    expect(screen.queryByText('Last known ready')).not.toBeInTheDocument();
  });

  it('lists challenges in the table and shows the selected row detail beneath it', async () => {
    mocks.state.challenges = [headerMaze, uploadRiddle];
    render(<ChallengeAdminView />);

    const rows = screen.getAllByRole('row');
    expect(rows).toHaveLength(3);
    expect(screen.getByRole('columnheader', { name: 'Challenge' })).toBeVisible();
    expect(screen.getByRole('columnheader', { name: 'Points' })).toBeVisible();
    expect(screen.getByRole('link', { name: 'Player preview' })).toHaveAttribute(
      'href',
      '/challenges?challenge=challenge-1'
    );
    expect(screen.getByText('100')).toBeVisible();
    expect(screen.getByText('500 to 100')).toBeVisible();
    expect(screen.getByRole('gridcell', { name: 'Published' })).toBeVisible();
    expect(screen.getByRole('gridcell', { name: 'Draft' })).toBeVisible();

    expect(screen.getByRole('heading', { name: 'Header maze' })).toBeVisible();
    expect(screen.getByText('Inspect the proxy chain.')).toBeVisible();
    expect(screen.getByText('Static flag')).toBeVisible();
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
    expect(screen.getByText('Remote service')).toBeVisible();
    expect(screen.getByText('5')).toBeVisible();
  });

  it('keeps the error state with a retry action', () => {
    mocks.state.error = 'Challenges could not be loaded.';
    render(<ChallengeAdminView />);

    expect(screen.getByText('Challenges could not be loaded.')).toBeVisible();
    fireEvent.click(screen.getByRole('button', { name: 'Refresh' }));
    expect(mocks.refreshChallenges).toHaveBeenCalledTimes(1);
  });

  it('filters the catalog and keeps the active preview aligned with the results', () => {
    mocks.state.challenges = [headerMaze, uploadRiddle];
    render(<ChallengeAdminView />);

    fireEvent.change(screen.getByRole('searchbox', { name: 'Find challenges' }), {
      target: { value: 'proxy' }
    });
    expect(screen.queryByText('Upload riddle')).not.toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'Header maze' })).toBeVisible();
  });

  it('imports the reviewed commit and refreshes the catalog', async () => {
    const commit = '1234567890abcdef1234567890abcdef12345678';
    mocks.get.mockResolvedValue({
      data: {
        branch: 'release',
        commit,
        challenges: [
          {
            source_id: 'first-flag',
            name: 'First flag',
            manifest: 'warmup/challenge.yaml',
            status: 'new',
            delivery: 'content',
            attachment_count: 0
          }
        ]
      }
    });
    mocks.post.mockResolvedValue({
      data: { imported: 1, published_drafts: 0, skipped: 0, commit }
    });
    render(<ChallengeAdminView />);

    fireEvent.click(screen.getByRole('button', { name: 'Import from Git' }));
    const importButton = await screen.findByRole('button', { name: 'Import 1 challenge' });
    expect(screen.getByText('warmup/challenge.yaml')).toBeVisible();
    fireEvent.click(importButton);
    await waitFor(() => expect(mocks.refreshChallenges).toHaveBeenCalledTimes(1));
    expect(mocks.post).toHaveBeenCalledWith(
      '/api/v1/events/{event_id}/challenge-import',
      expect.objectContaining({ body: { commit, publish: false } })
    );
  });

  it('publishes a ready draft when the preview contains no new challenges', async () => {
    const commit = '1234567890abcdef1234567890abcdef12345678';
    mocks.get.mockResolvedValue({
      data: {
        branch: 'release',
        commit,
        challenges: [
          {
            source_id: 'relay',
            name: 'Relay station',
            manifest: 'relay/challenge.yml',
            status: 'ready_to_publish',
            delivery: 'shared',
            provider: 'docker',
            attachment_count: 0
          }
        ]
      }
    });
    mocks.post.mockResolvedValue({
      data: { imported: 0, published_drafts: 1, skipped: 0, commit }
    });
    render(<ChallengeAdminView />);

    fireEvent.click(screen.getByRole('button', { name: 'Import from Git' }));
    const publishButton = await screen.findByRole('button', { name: 'Publish 1 draft' });
    expect(screen.getByText('Ready to publish')).toBeVisible();
    fireEvent.click(publishButton);
    await waitFor(() => expect(mocks.refreshChallenges).toHaveBeenCalledTimes(1));
    expect(mocks.post).toHaveBeenCalledWith(
      '/api/v1/events/{event_id}/challenge-import',
      expect.objectContaining({ body: { commit, publish: true } })
    );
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
