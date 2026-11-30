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
    solved_challenge_ids: ['challenge-web', 'challenge-pwn'],
    first_blood_ids: [],
    second_blood_ids: [],
    third_blood_ids: [],
    solves: 2
  },
  {
    competitor_id: 'user-1',
    competitor_kind: 'user',
    name: 'Rei',
    rank: 2,
    reached_at: '2026-07-23T10:05:00Z',
    score: 150,
    solved_challenge_ids: ['challenge-web'],
    first_blood_ids: [],
    second_blood_ids: [],
    third_blood_ids: [],
    solves: 1
  }
];

describe('buildScoreboardMatrix', () => {
  it('orders columns by canonical category order', () => {
    const matrix = buildScoreboardMatrix(challenges, []);

    expect(matrix.challenges.map((entry) => entry.category)).toEqual(['Web', 'Pwn', 'Crypto']);
    expect(matrix.challenges.map((entry) => entry.points)).toEqual([150, 500, 400]);
  });

  it('marks exactly the challenges each competitor solved', () => {
    const matrix = buildScoreboardMatrix(challenges, rows);

    expect(matrix.solvedByCompetitor.get('team-1')).toEqual(
      new Set(['challenge-web', 'challenge-pwn'])
    );
    expect(matrix.solvedByCompetitor.get('user-1')).toEqual(new Set(['challenge-web']));
    expect(matrix.solveCountByChallenge.get('challenge-web')).toBe(2);
    expect(matrix.solveCountByChallenge.get('challenge-crypto')).toBe(0);
  });

  it('records blood places per competitor', () => {
    const matrix = buildScoreboardMatrix(challenges, [
      { ...rows[0]!, first_blood_ids: ['challenge-pwn'], third_blood_ids: ['challenge-web'] }
    ]);

    expect(matrix.bloodByCompetitor.get('team-1')?.get('challenge-pwn')).toBe(1);
    expect(matrix.bloodByCompetitor.get('team-1')?.get('challenge-web')).toBe(3);
    expect(matrix.bloodByCompetitor.get('team-1')?.get('challenge-crypto')).toBeUndefined();
  });

  it('ignores solves of challenges that are no longer published', () => {
    const matrix = buildScoreboardMatrix(challenges, [
      { ...rows[0]!, solved_challenge_ids: ['challenge-web', 'challenge-retired'] }
    ]);

    expect(matrix.solvedByCompetitor.get('team-1')).toEqual(new Set(['challenge-web']));
  });

  it('returns an empty matrix without challenges', () => {
    const matrix = buildScoreboardMatrix([], rows);

    expect(matrix.challenges).toEqual([]);
    expect(matrix.solvedByCompetitor.get('team-1')).toEqual(new Set());
  });
});
