import { render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { OverviewHome } from './overview-home';

const eventMocks = vi.hoisted(() => ({
  event: {
    description: 'Season opening jeopardy.',
    ends_at: null as string | null,
    id: 'event-1',
    name: 'Foxden Invitational',
    participation: 'team',
    starts_at: '2026-11-30T06:00:00Z',
    state: 'live'
  }
}));

vi.mock('@/app/event-context', () => ({
  useEvent: () => ({
    challenges: [],
    error: null,
    isLoading: false,
    selectedEvent: eventMocks.event
  })
}));

vi.mock('@/app/event-standing-context', () => ({
  useEventStanding: () => ({ rows: [], self: null, standing: null, status: 'ready' })
}));

beforeEach(() => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  vi.setSystemTime(new Date('2026-11-30T09:30:00Z'));
  eventMocks.event = {
    ...eventMocks.event,
    ends_at: null,
    state: 'live'
  };
});

afterEach(() => {
  vi.useRealTimers();
});

describe('OverviewHome', () => {
  it('shows the event identity, start, and configured description', () => {
    render(<OverviewHome />);

    expect(screen.getByRole('heading', { name: 'Foxden Invitational' })).toBeVisible();
    expect(screen.getByText('From Nov 30, 06:00 UTC')).toBeVisible();
    expect(screen.getByText('Season opening jeopardy.')).toBeVisible();
  });

  it('counts down to a future start', () => {
    eventMocks.event.state = 'scheduled';
    eventMocks.event.starts_at = '2026-11-30T12:00:00Z';

    render(<OverviewHome />);

    expect(screen.getByText('Starts in 2h 30m')).toBeVisible();
    eventMocks.event.starts_at = '2026-11-30T06:00:00Z';
  });

  it('spans the schedule window and counts down to the end', () => {
    eventMocks.event.ends_at = '2026-12-02T06:00:00Z';

    render(<OverviewHome />);

    expect(screen.getByText('Nov 30, 06:00 UTC to Dec 2, 06:00 UTC')).toBeVisible();
    expect(screen.getByText('Ends in 1d 20h')).toBeVisible();
  });

  it('names a terminal or paused phase instead of a countdown', () => {
    for (const [state, expected] of [
      ['paused', 'Paused'],
      ['ended', 'Ended'],
      ['archived', 'Ended']
    ] as const) {
      eventMocks.event.state = state;
      const view = render(<OverviewHome />);

      expect(screen.getByText(expected)).toBeVisible();
      view.unmount();
    }
  });

  it('invites the next action when no challenges are published', () => {
    render(<OverviewHome />);

    expect(screen.getByRole('link', { name: 'Open challenges' })).toHaveAttribute(
      'href',
      '/challenges'
    );
    expect(screen.getByText('No challenges published')).toBeVisible();
  });
});
