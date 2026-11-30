import { render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';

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

beforeEach(() => {
  eventMocks.event = {
    ...eventMocks.event,
    ends_at: null,
    state: 'live'
  };
});

describe('OverviewHome', () => {
  it('shows the event identity, timing, and configured description', () => {
    render(<OverviewHome />);

    expect(screen.getByRole('heading', { name: 'Foxden Invitational' })).toBeVisible();
    expect(screen.getByText('Started Nov 30, 2026, 6:00 AM UTC')).toBeVisible();
    expect(screen.getByText('Season opening jeopardy.')).toBeVisible();
  });

  it('labels a future start plainly for scheduled events', () => {
    eventMocks.event.state = 'scheduled';

    render(<OverviewHome />);

    expect(screen.getByText('Starts Nov 30, 2026, 6:00 AM UTC')).toBeVisible();
  });

  it('spans the schedule window when both ends exist', () => {
    eventMocks.event.ends_at = '2026-12-02T06:00:00Z';

    render(<OverviewHome />);

    expect(screen.getByText('Nov 30, 2026, 6:00 AM UTC to Dec 2, 2026, 6:00 AM UTC')).toBeVisible();
  });

  it('stays quiet while the event is live', () => {
    render(<OverviewHome />);

    expect(screen.queryByText('This event is paused.')).not.toBeInTheDocument();
    expect(screen.queryByText('This event has ended.')).not.toBeInTheDocument();
    expect(screen.queryByText('This event is archived.')).not.toBeInTheDocument();
  });

  it('announces paused, ended, and archived events', () => {
    for (const state of ['paused', 'ended', 'archived'] as const) {
      eventMocks.event.state = state;
      const view = render(<OverviewHome />);
      const expected =
        state === 'paused'
          ? 'This event is paused.'
          : state === 'ended'
            ? 'This event has ended.'
            : 'This event is archived.';

      expect(screen.getByText(expected)).toBeVisible();
      view.unmount();
    }
  });
});
