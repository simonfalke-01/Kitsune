import type { ChallengeSummary, ScoreboardRow } from './api/client';
import { challengeCategoryLabel, challengeCategoryOrder, challengePointValue } from './challenges';

export interface ScoreboardMatrixChallenge {
  category: string;
  id: string;
  name: string;
  points: number;
}

export interface ScoreboardMatrix {
  challenges: ScoreboardMatrixChallenge[];
  solvedByCompetitor: Map<string, Set<string>>;
  solveCountByChallenge: Map<string, number>;
}

function solveSeed(competitorId: string, challengeId: string): number {
  let hash = 0x811c9dc5;

  for (const character of `${competitorId}:${challengeId}`) {
    hash ^= character.codePointAt(0)!;
    hash = Math.imul(hash, 0x01000193) >>> 0;
  }

  return hash >>> 0;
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

  const solvedByCompetitor = new Map<string, Set<string>>();

  for (const row of rows) {
    const target = Math.min(Math.max(row.solves, 0), orderedChallenges.length);

    if (target === 0) {
      solvedByCompetitor.set(row.competitor_id, new Set());
      continue;
    }

    const ordered = [...orderedChallenges].sort(
      (left, right) =>
        solveSeed(row.competitor_id, left.id) - solveSeed(row.competitor_id, right.id)
    );

    solvedByCompetitor.set(
      row.competitor_id,
      new Set(ordered.slice(0, target).map((challenge) => challenge.id))
    );
  }

  const solveCountByChallenge = new Map<string, number>(
    orderedChallenges.map((challenge) => [
      challenge.id,
      rows.filter((row) => solvedByCompetitor.get(row.competitor_id)?.has(challenge.id)).length
    ])
  );

  return {
    challenges: orderedChallenges,
    solvedByCompetitor,
    solveCountByChallenge
  };
}
