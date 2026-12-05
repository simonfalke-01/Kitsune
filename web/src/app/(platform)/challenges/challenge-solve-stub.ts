import type { ChartSeries } from '@/lib/visualization/types';
import { challengePointValue, challengeProgress, type ChallengeExperience } from '@/lib/challenges';

export interface ChallengeCompetitorStub {
  avatarUrl?: string | null;
  id: string;
  name: string;
}

export interface ChallengeSolveEntry {
  avatarUrl?: string | null;
  competitorId: string;
  competitorName: string;
  deltaMs: number;
  globalRank?: number;
  id: string;
  isSelf: boolean;
  rank: number;
  solvedAt: string;
}

export interface ChallengeSolveContext {
  currentCompetitor: ChallengeCompetitorStub;
  entries: ChallengeSolveEntry[];
  eventStartedAt: string | null;
  selfEntry: ChallengeSolveEntry | null;
  totalSolves: number | null;
}

export interface ChallengeNearbyStandingStub {
  id: string;
  isSelf: boolean;
  name: string;
  points: number;
  rank: number;
}

export interface ChallengeEventStandingStub {
  nearbySeries: ChartSeries<null>[];
  nearbyStandings: ChallengeNearbyStandingStub[];
  rank: number;
  scoreSeries: ChartSeries<null>;
  totalCompetitors: number;
}

const teamAdjectives = [
  'Amber',
  'Arc',
  'Cipher',
  'Copper',
  'Delta',
  'Ember',
  'Glass',
  'Ivory',
  'Lantern',
  'Lunar',
  'Paper',
  'Quiet',
  'Signal',
  'Silver',
  'Velvet',
  'Wild'
] as const;

const teamNouns = [
  'Circuit',
  'Collective',
  'Foxes',
  'Garden',
  'Guild',
  'Index',
  'Kernel',
  'Moths',
  'Packet',
  'Relay',
  'Rooks',
  'Signal',
  'Stack',
  'Syndicate',
  'Thread',
  'Workshop'
] as const;

const fallbackEventStart = '2026-07-25T08:00:00.000Z';
const minute = 60_000;
const scoreWindow = 8 * 60 * minute;

function stableHash(value: string): number {
  let hash = 2_166_136_261;

  for (const character of value) {
    hash ^= character.codePointAt(0) ?? 0;
    hash = Math.imul(hash, 16_777_619);
  }

  return hash >>> 0;
}

function resolvedEventStart(value: string | null | undefined): string {
  if (!value || !Number.isFinite(Date.parse(value))) {
    return fallbackEventStart;
  }

  return new Date(value).toISOString();
}

function generatedTeamName(seed: number, index: number): string {
  const adjective = teamAdjectives[(seed + index * 7) % teamAdjectives.length] ?? 'Quiet';
  const noun = teamNouns[(seed * 3 + index * 11) % teamNouns.length] ?? 'Circuit';
  return `${adjective} ${noun}`;
}

function solveTotal(challenge: ChallengeExperience): number {
  if (typeof challenge.solveCount === 'number') {
    return Math.max(challenge.solved ? 1 : 0, challenge.solveCount);
  }

  const generated = stableHash(`${challenge.event_id}:${challenge.id}:solves`) % 32;
  return Math.max(challenge.solved ? 1 : 0, generated);
}

function distributeScore(total: number, count: number): number[] {
  if (total <= 0 || count <= 0) {
    return [];
  }

  const base = Math.floor(total / count);
  const remainder = total % count;

  return Array.from({ length: count }, (_, index) => base + (index < remainder ? 1 : 0));
}

export function createChallengeSolveContextStub(input: {
  challenge: ChallengeExperience;
  currentCompetitor: ChallengeCompetitorStub;
  eventStartedAt?: string | null;
}): ChallengeSolveContext {
  const eventStartedAt = resolvedEventStart(input.eventStartedAt);
  const eventStartMs = Date.parse(eventStartedAt);
  const seed = stableHash(`${input.challenge.event_id}:${input.challenge.id}`);
  const totalSolves = solveTotal(input.challenge);
  const firstSolveMs = eventStartMs + (20 + (seed % 71)) * minute;
  const selfRank = input.challenge.solved
    ? seed % 7 === 0
      ? 1
      : 1 + (stableHash(`${input.challenge.id}:self`) % totalSolves)
    : null;
  let solvedAtMs = firstSolveMs;
  const entries = Array.from({ length: totalSolves }, (_, index): ChallengeSolveEntry => {
    const rank = index + 1;

    if (rank > 1) {
      solvedAtMs += (4 + (stableHash(`${input.challenge.id}:${rank}`) % 31)) * minute;
    }

    const isSelf = rank === selfRank;
    const competitorId = isSelf
      ? input.currentCompetitor.id
      : `solve-${input.challenge.id}-${rank}`;

    return {
      avatarUrl: isSelf ? input.currentCompetitor.avatarUrl : null,
      competitorId,
      competitorName: isSelf ? input.currentCompetitor.name : generatedTeamName(seed, index),
      deltaMs: solvedAtMs - firstSolveMs,
      globalRank: 1 + (stableHash(`${competitorId}:standing`) % 128),
      id: `${input.challenge.id}:${competitorId}`,
      isSelf,
      rank,
      solvedAt: new Date(solvedAtMs).toISOString()
    };
  });

  return {
    currentCompetitor: input.currentCompetitor,
    entries,
    eventStartedAt,
    selfEntry: selfRank ? (entries[selfRank - 1] ?? null) : null,
    totalSolves
  };
}

export function createChallengeSolveContextMap(input: {
  challenges: readonly ChallengeExperience[];
  currentCompetitor: ChallengeCompetitorStub;
  eventStartedAt?: string | null;
}): ReadonlyMap<string, ChallengeSolveContext> {
  return new Map(
    input.challenges.map((challenge) => [
      challenge.id,
      createChallengeSolveContextStub({
        challenge,
        currentCompetitor: input.currentCompetitor,
        eventStartedAt: input.eventStartedAt
      })
    ])
  );
}

export function appendCurrentCompetitorSolve(
  context: ChallengeSolveContext,
  currentCompetitor: ChallengeCompetitorStub,
  solvedAt: string
): ChallengeSolveContext {
  if (context.selfEntry) {
    return context;
  }

  const parsedSolvedAt = Date.parse(solvedAt);
  const firstSolveAt = context.entries[0]
    ? Date.parse(context.entries[0].solvedAt)
    : parsedSolvedAt;
  const resolvedSolvedAt = Number.isFinite(parsedSolvedAt)
    ? parsedSolvedAt
    : Math.max(Date.parse(context.eventStartedAt ?? fallbackEventStart), firstSolveAt);
  const rank = (context.totalSolves ?? 0) + 1;
  const selfEntry: ChallengeSolveEntry = {
    avatarUrl: currentCompetitor.avatarUrl,
    competitorId: currentCompetitor.id,
    competitorName: currentCompetitor.name,
    deltaMs: Math.max(0, resolvedSolvedAt - firstSolveAt),
    globalRank: 1 + (stableHash(`${currentCompetitor.id}:standing`) % 128),
    id: `self:${currentCompetitor.id}:${rank}`,
    isSelf: true,
    rank,
    solvedAt: new Date(resolvedSolvedAt).toISOString()
  };

  return {
    ...context,
    currentCompetitor,
    entries: [...context.entries, selfEntry],
    selfEntry,
    totalSolves: rank
  };
}

export function createChallengeEventStandingStub(input: {
  challenges: readonly ChallengeExperience[];
  currentCompetitor: ChallengeCompetitorStub;
  eventId: string;
  eventStartedAt?: string | null;
}): ChallengeEventStandingStub {
  const progress = challengeProgress(input.challenges);
  const seed = stableHash(`${input.eventId}:${input.currentCompetitor.id}:standing`);
  const totalCompetitors = 64 + (seed % 96);
  const progressRatio = progress.total === 0 ? 0 : progress.solved / progress.total;
  const rank = Math.max(1, Math.round(totalCompetitors - progressRatio * (totalCompetitors - 1)));
  const eventStartMs = Date.parse(resolvedEventStart(input.eventStartedAt));
  const nearbyStandingCount = Math.min(7, totalCompetitors);
  const nearbyStandingStart = Math.min(
    Math.max(1, rank - Math.floor(nearbyStandingCount / 2)),
    totalCompetitors - nearbyStandingCount + 1
  );
  const nearbyStandings = Array.from(
    { length: nearbyStandingCount },
    (_, index): ChallengeNearbyStandingStub => {
      const competitorRank = nearbyStandingStart + index;
      const isSelf = competitorRank === rank;
      const competitorSeed = stableHash(`${input.eventId}:standing:${competitorRank}`);

      return {
        id: isSelf ? input.currentCompetitor.id : `${input.eventId}:standing:${competitorRank}`,
        isSelf,
        name: isSelf
          ? input.currentCompetitor.name
          : generatedTeamName(competitorSeed, competitorRank),
        points: Math.max(0, progress.earnedPoints + (rank - competitorRank) * 75),
        rank: competitorRank
      };
    }
  );

  function scoreSeries(
    id: string,
    label: string,
    finalScore: number,
    increments: readonly number[],
    tone: number,
    isEmphasized = false
  ): ChartSeries<null> {
    const intervalWeights = increments.map(
      (_, index) => 2 + (stableHash(`${id}:score-interval:${index}`) % 7)
    );
    const trailingWeight = 2 + (stableHash(`${id}:score-tail`) % 7);
    const totalWeight = intervalWeights.reduce((total, weight) => total + weight, trailingWeight);
    let elapsedWeight = 0;
    let cumulativeScore = 0;
    const scorePoints = increments.map((increment, index) => {
      elapsedWeight += intervalWeights[index] ?? 0;
      cumulativeScore += increment;

      return {
        id: `${id}:score:${index + 1}`,
        label: `Solve ${index + 1}`,
        metadata: null,
        x: eventStartMs + Math.round((elapsedWeight / totalWeight) * scoreWindow),
        y: cumulativeScore
      };
    });

    return {
      id,
      isEmphasized,
      label,
      points: [
        {
          id: `${id}:score:start`,
          label: 'Start',
          metadata: null,
          x: eventStartMs,
          y: 0
        },
        ...scorePoints,
        {
          id: `${id}:score:current`,
          label: 'Current score',
          metadata: null,
          x: eventStartMs + scoreWindow,
          y: finalScore
        }
      ],
      tone
    };
  }

  const currentScoreIncrements = input.challenges
    .filter((challenge) => challenge.solved)
    .map(challengePointValue);
  const nearbySeries = nearbyStandings.map((standing, index) => {
    const scoreIncrements = standing.isSelf
      ? currentScoreIncrements
      : distributeScore(
          standing.points,
          Math.min(7, Math.max(1, Math.round(standing.points / 75)))
        );

    return scoreSeries(
      standing.isSelf ? `${input.eventId}:self-score` : `${standing.id}:score`,
      standing.name,
      standing.points,
      scoreIncrements,
      standing.isSelf ? 0 : index + 1,
      standing.isSelf
    );
  });
  const currentSeries = nearbySeries.find((series) => series.isEmphasized);

  if (!currentSeries) {
    throw new Error('Nearby standings must include the current competitor.');
  }

  return {
    nearbySeries,
    nearbyStandings,
    rank,
    scoreSeries: currentSeries,
    totalCompetitors
  };
}

export function solveCountLabel(count: number): string {
  return `${count.toLocaleString()} ${count === 1 ? 'solve' : 'solves'}`;
}

export function formatSolveDelta(deltaMs: number): string {
  if (deltaMs <= 0) {
    return 'Same time';
  }

  const totalMinutes = Math.max(1, Math.round(deltaMs / minute));
  const days = Math.floor(totalMinutes / 1_440);
  const hours = Math.floor((totalMinutes % 1_440) / 60);
  const minutes = totalMinutes % 60;

  if (days > 0) {
    return `+${days}d ${hours}h`;
  }

  if (hours > 0) {
    return `+${hours}h ${minutes}m`;
  }

  return `+${minutes}m`;
}

export function formatSolveElapsedTime(solvedAt: string, eventStartedAt: string): string {
  const elapsedMs = Date.parse(solvedAt) - Date.parse(eventStartedAt);
  const totalMinutes = Math.max(1, Math.round(elapsedMs / minute));
  const days = Math.floor(totalMinutes / 1_440);
  const hours = Math.floor((totalMinutes % 1_440) / 60);
  const minutes = totalMinutes % 60;

  if (days > 0) {
    return hours > 0 ? `${days}d ${hours}h` : `${days}d`;
  }

  if (hours > 0) {
    return minutes > 0 ? `${hours}h ${minutes}min` : `${hours}h`;
  }

  return `${minutes}min`;
}

export function formatSolveTimestamp(value: string): string {
  const timestamp = new Date(value);

  if (!Number.isFinite(timestamp.getTime())) {
    return 'Unavailable';
  }

  const months = [
    'Jan',
    'Feb',
    'Mar',
    'Apr',
    'May',
    'Jun',
    'Jul',
    'Aug',
    'Sep',
    'Oct',
    'Nov',
    'Dec'
  ] as const;
  const month = months[timestamp.getUTCMonth()] ?? 'Jan';
  const day = String(timestamp.getUTCDate()).padStart(2, '0');
  const hour = String(timestamp.getUTCHours()).padStart(2, '0');
  const minute = String(timestamp.getUTCMinutes()).padStart(2, '0');

  return `${month} ${day} at ${hour}:${minute} UTC`;
}
