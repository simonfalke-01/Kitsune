import { describe, expect, it } from 'vitest';

import type { ScoreboardRow } from './api/client';
import {
  competitorProfilePath,
  filterScoreboardRows,
  parseScoreboardUrlState,
  scoreboardSearchIsActive,
  sortScoreboardRows
} from './scoreboard';

const rows: ScoreboardRow[] = [
  {
    competitor_id: 'team-1',
    competitor_kind: 'team',
    name: 'Foxden',
    rank: 1,
    reached_at: '2026-07-23T10:00:00Z',
    score: 500,
    solved_challenge_ids: [],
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
    score: 300,
    solved_challenge_ids: [],
    first_blood_ids: [],
    second_blood_ids: [],
    third_blood_ids: [],
    solves: 1
  }
];

describe('scoreboard helpers', () => {
  it('activates search at two characters and filters names or kinds', () => {
    expect(scoreboardSearchIsActive('f')).toBe(false);
    expect(scoreboardSearchIsActive('fo')).toBe(true);
    expect(filterScoreboardRows(rows, 'fo')).toEqual([rows[0]]);
    expect(filterScoreboardRows(rows, 'individual')).toEqual([rows[1]]);
  });

  it('parses stable URL state and ignores short search values', () => {
    expect(parseScoreboardUrlState(new URLSearchParams('search=f&division=division-1'))).toEqual({
      divisionId: 'division-1',
      search: '',
      sort: 'rank'
    });
    expect(parseScoreboardUrlState(new URLSearchParams('search=fox'))).toEqual({
      divisionId: null,
      search: 'fox',
      sort: 'rank'
    });
    expect(parseScoreboardUrlState(new URLSearchParams('sort=solves&search=f'))).toEqual({
      divisionId: null,
      search: '',
      sort: 'solves'
    });
    expect(parseScoreboardUrlState(new URLSearchParams('sort=nonsense'))).toEqual({
      divisionId: null,
      search: '',
      sort: 'rank'
    });
  });

  it('sorts rows by the selected dimension and keeps rank as the tiebreaker', () => {
    expect(sortScoreboardRows(rows, 'rank')).toEqual(rows);
    expect(sortScoreboardRows(rows, 'score')).toEqual([rows[0], rows[1]]);
    expect(sortScoreboardRows(rows, 'solves')).toEqual([rows[0], rows[1]]);

    const tied: ScoreboardRow = {
      competitor_id: 'team-2',
      competitor_kind: 'team',
      name: 'Alpha',
      rank: 3,
      reached_at: '2026-07-23T11:00:00Z',
      score: 500,
      solved_challenge_ids: [],
      first_blood_ids: [],
      second_blood_ids: [],
      third_blood_ids: [],
      solves: 2
    };
    const withTie = [tied, ...rows];

    expect(sortScoreboardRows(withTie, 'score').map((row) => row.competitor_id)).toEqual([
      'team-1',
      'team-2',
      'user-1'
    ]);
    expect(sortScoreboardRows(withTie, 'name').map((row) => row.competitor_id)).toEqual([
      'team-2',
      'team-1',
      'user-1'
    ]);
  });

  it('builds encoded competitor profile paths', () => {
    expect(competitorProfilePath('team', 'team/1')).toBe('/competitors/team/team%2F1');
  });
});
