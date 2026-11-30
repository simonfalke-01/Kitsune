import { fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';

import { WeightedSegmentBar } from './weighted-segment-bar';

describe('WeightedSegmentBar', () => {
  it('preserves numeric weights and exposes details to focus and navigation', async () => {
    render(
      <WeightedSegmentBar
        ariaLabel="Web challenge points"
        maximumValue={3_000}
        items={[
          {
            href: '/challenges?challenge=cache',
            id: 'cache',
            label: 'Open Cache rules, 1000 pts, 12 solves, Unsolved',
            tone: 'blue',
            tooltip: 'Cache rules, 1000 points, 12 solves, Unsolved',
            value: 1_000
          },
          {
            href: '/challenges?challenge=origin',
            id: 'origin',
            isEmphasized: true,
            label: 'Open Origin story, 500 pts, 5 solves, Solved',
            tone: 'blue',
            tooltip: 'Origin story, 500 points, 5 solves, Solved',
            value: 500
          }
        ]}
      />
    );

    const cache = screen.getByRole('link', { name: /Open Cache rules/ });
    const origin = screen.getByRole('link', { name: /Open Origin story/ });

    expect(cache).toHaveAttribute('href', '/challenges?challenge=cache');
    expect(cache.closest('ol')).toHaveStyle({ '--segment-bar-width': '50%' });
    expect(cache.closest('li')).toHaveStyle({ '--segment-weight': '1000' });
    expect(origin.closest('li')).toHaveStyle({ '--segment-weight': '500' });

    fireEvent.pointerMove(document.body, { pointerType: 'mouse' });
    fireEvent.pointerEnter(cache, { pointerType: 'mouse' });
    expect(await screen.findByRole('tooltip')).toHaveTextContent(
      'Cache rules, 1000 points, 12 solves, Unsolved'
    );
  });

  it('renders informational segments as buttons without an empty href', () => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});

    render(
      <WeightedSegmentBar
        ariaLabel="Foxden earned points by category"
        items={[
          {
            id: 'web',
            label: 'Web 400 points',
            tone: 'blue',
            tooltip: 'Web, 4 solved, 400 points',
            value: 400
          },
          {
            id: 'crypto',
            isEmphasized: true,
            label: 'Crypto 300 points',
            tone: 'violet',
            tooltip: 'Crypto, 3 solved, 300 points',
            value: 300
          }
        ]}
      />
    );

    const segments = screen.getAllByRole('button');
    expect(segments).toHaveLength(2);
    expect(segments[0]).not.toHaveAttribute('href');

    const hrefWarnings = errorSpy.mock.calls
      .map((call) => String(call[0]))
      .filter((message) => message.includes('empty string'));
    expect(hrefWarnings).toEqual([]);
    errorSpy.mockRestore();
  });
});
