import { describe, expect, it } from 'vitest';

import type { ChallengeSummary, ScoreboardRow } from './api/client';
import { buildScoreboardMatrix } from './scoreboard-matrix';

function challenge(id: string, name: string, category: string, points: number): ChallengeSummary {
  return {
    category,
    description: `${name} description`,
    event_id: 'event',
    id,
    kind: { type: 'static_flag' },
    max_attempts: null,
    name,
    position: 0,
    scoring: { kind: 'static', points },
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
  };
}

const challenges = [
  challenge('challenge-crypto', 'Prime Suspect', 'Crypto', 400),
  challenge('challenge-web', 'Cookie Jar', 'Web', 150),
  challenge('challenge-pwn', 'After Hours', 'Pwn', 500)
];

const rows: ScoreboardRow[] = [
  {
    competitor_id: 'team-1',
    competitor_kind: 'team',
    name: 'Foxden',
    rank: 1,
    reached_at: '2026-07-23T10:00:00Z',
    score: 900,
    solves: 2
  },
  {
    competitor_id: 'user-1',
    competitor_kind: 'user',
    name: 'Rei',
    rank: 2,
    reached_at: '2026-07-23T10:05:00Z',
    score: 150,
    solves: 1
  }
];

describe('buildScoreboardMatrix', () => {
  it('orders columns by canonical category order', () => {
    const matrix = buildScoreboardMatrix(challenges, []);

    expect(matrix.challenges.map((entry) => entry.category)).toEqual(['Web', 'Pwn', 'Crypto']);
    expect(matrix.challenges.map((entry) => entry.points)).toEqual([150, 500, 400]);
  });

  it('matches each competitor solve count and stays deterministic', () => {
    const first = buildScoreboardMatrix(challenges, rows);
    const second = buildScoreboardMatrix(challenges, rows);

    expect(first.solvedByCompetitor.get('team-1')?.size).toBe(2);
    expect(first.solvedByCompetitor.get('user-1')?.size).toBe(1);
    expect(first.solveCountByChallenge.get('challenge-web')).toBe(
      [...first.solvedByCompetitor.values()].filter((solved) => solved.has('challenge-web')).length
    );

    for (const [competitorId, solved] of first.solvedByCompetitor) {
      expect([...solved]).toEqual([...second.solvedByCompetitor.get(competitorId)!]);
    }
  });

  it('clamps solve counts to the published challenge count', () => {
    const exaggerated = buildScoreboardMatrix(challenges, [
      {
        competitor_id: 'team-1',
        competitor_kind: 'team',
        name: 'Foxden',
        rank: 1,
        reached_at: '2026-07-23T10:00:00Z',
        score: 900,
        solves: 99
      },
      {
        competitor_id: 'user-1',
        competitor_kind: 'user',
        name: 'Rei',
        rank: 2,
        reached_at: '2026-07-23T10:05:00Z',
        score: 150,
        solves: 0
      }
    ]);

    expect(exaggerated.solvedByCompetitor.get('team-1')?.size).toBe(3);
    expect(exaggerated.solvedByCompetitor.get('user-1')).toEqual(new Set());
  });

  it('returns an empty matrix without challenges', () => {
    const matrix = buildScoreboardMatrix([], rows);

    expect(matrix.challenges).toEqual([]);
    expect(matrix.solvedByCompetitor.get('team-1')).toEqual(new Set());
  });
});
