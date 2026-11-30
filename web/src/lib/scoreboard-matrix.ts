import type { ChallengeSummary, ScoreboardRow } from './api/client';
import { challengeCategoryLabel, challengeCategoryOrder, challengePointValue } from './challenges';

export interface ScoreboardMatrixChallenge {
  category: string;
  id: string;
  name: string;
  points: number;
}

export type ScoreboardBloodPlace = 1 | 2 | 3;

export interface ScoreboardMatrix {
  /** First, second, and third solves per competitor and challenge. */
  bloodByCompetitor: Map<string, Map<string, ScoreboardBloodPlace>>;
  challenges: ScoreboardMatrixChallenge[];
  solvedByCompetitor: Map<string, Set<string>>;
  solveCountByChallenge: Map<string, number>;
}

function compareMatrixChallenges(
  left: ScoreboardMatrixChallenge,
  right: ScoreboardMatrixChallenge
): number {
  return (
    challengeCategoryOrder(left.category) - challengeCategoryOrder(right.category) ||
    left.category.localeCompare(right.category) ||
    left.name.localeCompare(right.name)
  );
}

export function buildScoreboardMatrix(
  challenges: readonly ChallengeSummary[],
  rows: readonly ScoreboardRow[]
): ScoreboardMatrix {
  const orderedChallenges = challenges
    .map((challenge) => ({
      category: challengeCategoryLabel(challenge.category),
      id: challenge.id,
      name: challenge.name,
      points: challengePointValue(challenge)
    }))
    .sort(compareMatrixChallenges);

  const publishedIds = new Set(orderedChallenges.map((challenge) => challenge.id));
  const solvedByCompetitor = new Map<string, Set<string>>(
    rows.map((row) => [
      row.competitor_id,
      new Set(row.solved_challenge_ids.filter((challengeId) => publishedIds.has(challengeId)))
    ])
  );

  const solveCountByChallenge = new Map<string, number>(
    orderedChallenges.map((challenge) => [
      challenge.id,
      rows.filter((row) => solvedByCompetitor.get(row.competitor_id)?.has(challenge.id)).length
    ])
  );

  const bloodByCompetitor = new Map<string, Map<string, ScoreboardBloodPlace>>(
    rows.map((row) => {
      const places = new Map<string, ScoreboardBloodPlace>();
      const ranked: Array<[readonly string[], ScoreboardBloodPlace]> = [
        [row.first_blood_ids, 1],
        [row.second_blood_ids, 2],
        [row.third_blood_ids, 3]
      ];

      for (const [challengeIds, place] of ranked) {
        for (const challengeId of challengeIds) {
          if (publishedIds.has(challengeId)) {
            places.set(challengeId, place);
          }
        }
      }

      return [row.competitor_id, places];
    })
  );

  return {
    bloodByCompetitor,
    challenges: orderedChallenges,
    solvedByCompetitor,
    solveCountByChallenge
  };
}
