import { render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { AnnouncementAdminView } from './announcement-admin-view';
import type { Announcement } from '@/lib/notifications';

const mocks = vi.hoisted(() => ({
  canManage: { value: false },
  get: vi.fn()
}));

vi.mock('../../../event-context', () => ({
  useEvent: () => ({
    events: []
  })
}));

vi.mock('../../../realtime-context', () => ({
  useRealtime: () => ({
    isConnected: true,
    latest: null
  })
}));

vi.mock('../../../session-context', () => ({
  useSession: () => ({
    can: () => mocks.canManage.value,
    session: mocks.canManage.value ? { csrf_token: 'csrf-token' } : null
  })
}));

vi.mock('@/lib/api/client', () => ({
  api: {
    DELETE: vi.fn(),
    GET: mocks.get,
    POST: vi.fn()
  },
  errorMessage: (_error: unknown, fallback: string) => fallback
}));

const announcement: Announcement = {
  created_at: '2026-01-01T12:00:00Z',
  data: {
    body: 'Welcome to the event.',
    href: '/event',
    title: 'Kickoff'
  },
  event_id: null,
  expires_at: null,
  id: 'announcement-1',
  priority: 0,
  retracted_at: null
};

describe('AnnouncementAdminView', () => {
  beforeEach(() => {
    mocks.canManage.value = false;
    mocks.get.mockReset();
  });

  it('blocks the workspace without event management permission', () => {
    render(<AnnouncementAdminView />);

    expect(
      screen.getByText('Announcement management is unavailable for this account.')
    ).toBeVisible();
    expect(mocks.get).not.toHaveBeenCalled();
  });

  it('renders the header with the count meta and one publish action', async () => {
    mocks.canManage.value = true;
    mocks.get.mockResolvedValue({ data: [announcement] });

    render(<AnnouncementAdminView />);

    await waitFor(() => {
      expect(screen.getByText('Kickoff')).toBeVisible();
    });

    expect(screen.getByRole('heading', { name: 'Announcements' })).toBeVisible();
    expect(screen.getByText('1 announcement')).toBeVisible();
    expect(screen.getAllByRole('button', { name: 'Publish announcement' })).toHaveLength(1);
    expect(screen.getByRole('button', { name: 'Refresh' })).toBeVisible();
    expect(screen.getByText('Standard')).toBeVisible();
    expect(screen.getByText('Active')).toBeVisible();
    expect(screen.getByRole('button', { name: 'Retract' })).toBeVisible();
  });

  it('shows the empty state without repeating the publish action', async () => {
    mocks.canManage.value = true;
    mocks.get.mockResolvedValue({ data: [] });

    render(<AnnouncementAdminView />);

    await waitFor(() => {
      expect(screen.getByText('No announcements')).toBeVisible();
    });

    expect(screen.getAllByRole('button', { name: 'Publish announcement' })).toHaveLength(1);
  });
});
