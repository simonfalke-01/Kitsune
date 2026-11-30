import { describe, expect, it } from 'vitest';

import {
  competitorAvatarTone,
  competitorProfileHref,
  formatCompetitorElapsed
} from './competitors';

describe('competitor helpers', () => {
  it('derives a stable avatar tone from the competitor id', () => {
    const tones = ['blue', 'cyan', 'teal', 'lime', 'orange', 'pink', 'violet'] as const;
    const first = competitorAvatarTone('team-1');

    expect(first).toBe(competitorAvatarTone('team-1'));
    expect(tones).toContain(first);
    expect(tones).toContain(competitorAvatarTone('team-2'));
  });

  it('formats elapsed solve times in compact units', () => {
    const start = Date.parse('2026-11-30T06:00:00Z');

    expect(formatCompetitorElapsed(start, Date.parse('2026-11-30T06:11:00Z'))).toBe('11m');
    expect(formatCompetitorElapsed(start, Date.parse('2026-11-30T07:05:00Z'))).toBe('1h 5m');
    expect(formatCompetitorElapsed(start, Date.parse('2026-11-30T09:00:00Z'))).toBe('3h');
  });

  it('reports unavailable elapsed times for invalid or out-of-range values', () => {
    expect(formatCompetitorElapsed(Number.NaN, Date.now())).toBe('Unavailable');
    expect(formatCompetitorElapsed(2000, 1000)).toBe('Unavailable');
  });

  it('builds encoded profile paths', () => {
    expect(competitorProfileHref('team', 'team/1')).toBe('/competitors/team/team%2F1');
  });
});
