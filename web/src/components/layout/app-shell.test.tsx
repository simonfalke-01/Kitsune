import { fireEvent, render, screen, within } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { SessionProvider } from '@/app/session-context';
import { ThemeProvider } from '@/app/theme-context';
import type { Session } from '@/lib/api/client';
import { AppHeader, AppShell } from './app-shell';

const sessionFixture: Session = {
  csrf_token: 'csrf-token',
  expires_at: '2026-12-31T00:00:00Z',
  permissions: [],
  user: {
    display_name: 'Visual Kit',
    email: 'visual.kit@kitsune.test',
    email_verified: true,
    id: 'user-1',
    organization_id: 'org-1'
  }
};

interface EventFixture {
  id: string;
  name: string;
  participation?: 'individual' | 'team';
  state?: 'live';
}

const navigationMocks = vi.hoisted(() => ({
  eventContext: {
    challenges: [] as unknown[],
    events: [] as EventFixture[],
    selectEvent: vi.fn(),
    selectedEvent: null as EventFixture | null
  },
  pathname: '/overview',
  standing: null as null | {
    rank: number;
    score: number;
    scoreSeries: null;
    solves: number;
    totalCompetitors: number;
  }
}));

vi.mock('@/app/event-standing-context', () => ({
  useEventStanding: () => ({
    rows: [],
    self: null,
    standing: navigationMocks.standing,
    status: navigationMocks.standing ? 'ready' : 'idle'
  })
}));

vi.mock('@/app/event-context', () => ({
  useEvent: () => navigationMocks.eventContext
}));

vi.mock('@/lib/api/client', () => ({
  api: {
    GET: vi.fn().mockResolvedValue({ data: null }),
    POST: vi.fn().mockResolvedValue({ data: null })
  },
  errorMessage: (_error: unknown, fallback: string) => fallback
}));

vi.mock('@/components/notifications', () => ({
  NotificationCenter: () => <button type="button">Notifications</button>
}));

vi.mock('next/navigation', () => ({
  usePathname: () => navigationMocks.pathname,
  useRouter: () => ({
    refresh: vi.fn(),
    replace: vi.fn()
  })
}));

beforeEach(() => {
  navigationMocks.pathname = '/overview';
  navigationMocks.standing = null;
  navigationMocks.eventContext.events = [];
  navigationMocks.eventContext.selectedEvent = null;
  navigationMocks.eventContext.selectEvent = vi.fn();
  window.matchMedia = vi.fn().mockImplementation((query: string) => ({
    addEventListener: vi.fn(),
    matches: false,
    media: query,
    removeEventListener: vi.fn()
  }));
});

describe('AppHeader', () => {
  it('renders the notification bell inside the header', () => {
    render(
      <ThemeProvider>
        <SessionProvider initialSession={null}>
          <AppHeader />
        </SessionProvider>
      </ThemeProvider>
    );

    expect(
      within(screen.getByRole('banner')).getByRole('button', { name: 'Notifications' })
    ).toBeVisible();
  });

  it('uses the inset workspace navbar styling on standard routes', () => {
    render(
      <ThemeProvider>
        <SessionProvider initialSession={null}>
          <AppHeader />
        </SessionProvider>
      </ThemeProvider>
    );

    const header = screen.getByRole('banner');

    expect(header).not.toHaveClass('sticky');
    expect(header).toHaveClass(
      'mx-3',
      'mt-3',
      'overflow-hidden',
      'rounded-md',
      'bg-surface-raised'
    );
    expect(header).not.toHaveClass('border-b');
    expect(header.firstElementChild).toHaveClass('px-4');
    expect(header.firstElementChild).not.toHaveClass('sm:px-6', 'lg:px-8');
    expect(screen.getByRole('link', { name: 'Kitsune' })).toHaveClass('text-text');
    expect(screen.getByRole('link', { name: 'Overview' })).toHaveAttribute('aria-current', 'page');
    expect(screen.queryByRole('link', { name: 'Docs' })).toBeNull();

    fireEvent.click(screen.getByRole('button', { name: 'Open navigation' }));

    expect(screen.getByRole('menuitemradio', { name: 'Overview' })).toHaveAttribute(
      'aria-checked',
      'true'
    );
  });

  it('uses the floating shell and rounded main surface on every standard route', () => {
    navigationMocks.pathname = '/team';

    render(
      <ThemeProvider>
        <SessionProvider initialSession={null}>
          <AppShell>
            <span>Overview content</span>
          </AppShell>
        </SessionProvider>
      </ThemeProvider>
    );

    expect(screen.getByRole('link', { name: 'SML' })).toBeVisible();
    expect(screen.getByText('Overview content')).toBeVisible();
    expect(screen.getByRole('main')).toHaveClass(
      'm-3',
      'flex-1',
      'overflow-y-auto',
      'rounded-md',
      'bg-surface-raised',
      'p-4',
      'sm:p-6',
      'lg:p-8'
    );
  });

  it('offers event selection in the mobile menu when several events exist', async () => {
    navigationMocks.eventContext.events = [
      { id: 'event-a', name: 'Foxden Invitational' },
      { id: 'event-b', name: 'Foxden Open' }
    ];
    navigationMocks.eventContext.selectedEvent = {
      id: 'event-a',
      name: 'Foxden Invitational'
    };

    render(
      <ThemeProvider>
        <SessionProvider initialSession={null}>
          <AppShell>
            <span>Overview content</span>
          </AppShell>
        </SessionProvider>
      </ThemeProvider>
    );

    fireEvent.click(screen.getByRole('button', { name: 'Open navigation' }));

    const foxdenOpen = await screen.findByRole('menuitemradio', { name: 'Foxden Open' });
    expect(screen.getByRole('menuitemradio', { name: 'Foxden Invitational' })).toHaveAttribute(
      'aria-checked',
      'true'
    );
    expect(screen.getByRole('group', { name: 'Events' })).toBeVisible();

    fireEvent.click(foxdenOpen);

    expect(navigationMocks.eventContext.selectEvent).toHaveBeenCalledWith('event-b');

    fireEvent.click(screen.getByRole('button', { name: 'Open navigation' }));

    expect(screen.getByRole('menuitemradio', { name: 'Overview' })).toHaveAttribute(
      'aria-checked',
      'true'
    );
    expect(screen.getByRole('menuitemradio', { name: 'Foxden Invitational' })).toHaveAttribute(
      'aria-checked',
      'true'
    );
  });

  it('adds the admin entry only for event managers', async () => {
    render(
      <ThemeProvider>
        <SessionProvider
          initialSession={{
            ...sessionFixture,
            permissions: [...sessionFixture.permissions, 'event_manage']
          }}
        >
          <AppShell>
            <span>Overview content</span>
          </AppShell>
        </SessionProvider>
      </ThemeProvider>
    );

    expect(screen.getByRole('link', { name: 'Admin' })).toHaveAttribute('href', '/admin');
    expect(screen.queryByRole('link', { name: 'Docs' })).toBeNull();

    fireEvent.click(screen.getByRole('button', { name: 'Open navigation' }));

    const items = await screen.findAllByRole('menuitemradio');
    expect(items.map((item) => item.textContent)).toEqual([
      'Overview',
      'Challenges',
      'Scoreboard',
      'Team',
      'Admin'
    ]);
  });

  it('keeps the mobile menu to navigation when one event exists', async () => {
    navigationMocks.eventContext.events = [{ id: 'event-a', name: 'Foxden Invitational' }];

    render(
      <ThemeProvider>
        <SessionProvider initialSession={null}>
          <AppShell>
            <span>Overview content</span>
          </AppShell>
        </SessionProvider>
      </ThemeProvider>
    );

    fireEvent.click(screen.getByRole('button', { name: 'Open navigation' }));

    const items = await screen.findAllByRole('menuitemradio');
    expect(items.map((item) => item.textContent)).toEqual([
      'Overview',
      'Challenges',
      'Scoreboard',
      'Team'
    ]);
  });

  it('offers the book on desktop and mobile for platform administrators', async () => {
    render(
      <ThemeProvider>
        <SessionProvider
          initialSession={{ ...sessionFixture, permissions: ['event_manage', 'platform_manage'] }}
        >
          <AppHeader />
        </SessionProvider>
      </ThemeProvider>
    );

    expect(screen.getByRole('link', { name: 'Docs' })).toHaveAttribute('href', '/docs');

    fireEvent.click(screen.getByRole('button', { name: 'Open navigation' }));

    expect(await screen.findByRole('menuitemradio', { name: 'Docs' })).toHaveAttribute(
      'href',
      '/docs'
    );
  });

  it('shows the same rank readout and solve rail on every route', () => {
    navigationMocks.eventContext.events = [{ id: 'event-a', name: 'Foxden Invitational' }];
    navigationMocks.eventContext.selectedEvent = {
      id: 'event-a',
      name: 'Foxden Invitational',
      participation: 'individual',
      state: 'live'
    };
    navigationMocks.standing = {
      rank: 4,
      score: 900,
      scoreSeries: null,
      solves: 3,
      totalCompetitors: 55
    };

    for (const pathname of ['/overview', '/scoreboard', '/team', '/admin']) {
      navigationMocks.pathname = pathname;
      const view = render(
        <ThemeProvider>
          <SessionProvider initialSession={sessionFixture}>
            <AppShell>
              <span>Content</span>
            </AppShell>
          </SessionProvider>
        </ThemeProvider>
      );
      const banner = screen.getByRole('banner');

      expect(within(banner).getByRole('group', { name: 'Rank 4 of 55' })).toBeInTheDocument();
      expect(
        within(banner).getByRole('progressbar', { name: 'Event solve progress' })
      ).toBeInTheDocument();
      view.unmount();
    }
  });
});
