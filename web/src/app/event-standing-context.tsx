'use client';

import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode
} from 'react';

import { useEvent } from './event-context';
import { useRealtime } from './realtime-context';
import { useSession } from './session-context';
import {
  api,
  type CompetitorProfile,
  type ScoreHistory,
  type ScoreboardRow
} from '@/lib/api/client';
import { parseCompetitorKind, type CompetitorKind } from '@/lib/competitors';
import { buildScoreHistorySeries, buildSparklineSeries } from '@/lib/visualization/score-history';
import type { ChartSeries } from '@/lib/visualization/types';

export interface EventStandingSummary {
  rank: number;
  score: number;
  scoreSeries: ChartSeries | null;
  solves: number;
  totalCompetitors: number;
}

export interface EventStandingSelf {
  id: string;
  kind: CompetitorKind;
  name: string;
}

interface EventStandingContextValue {
  history: ScoreHistory | null;
  rows: readonly ScoreboardRow[];
  self: EventStandingSelf | null;
  standing: EventStandingSummary | null;
  status: 'error' | 'idle' | 'loading' | 'ready';
}

const EventStandingContext = createContext<EventStandingContextValue>({
  history: null,
  rows: [],
  self: null,
  standing: null,
  status: 'idle'
});

/** Rebuilds a running-score path from the newest solves when the competitor is outside the leading history series. */
function seriesFromProfile(profile: CompetitorProfile): ChartSeries | null {
  const standing = profile.standing;

  if (!standing || profile.recent_solves.length === 0) {
    return null;
  }

  const solves = [...profile.recent_solves].sort(
    (left, right) => Date.parse(left.solved_at) - Date.parse(right.solved_at)
  );
  let score = standing.score - solves.reduce((total, solve) => total + solve.awarded_points, 0);
  const firstAt = Date.parse(solves[0]?.solved_at ?? '');
  const points = [
    {
      id: `${profile.competitor_id}-start`,
      label: profile.name,
      metadata: null,
      x: firstAt - 1,
      y: score
    }
  ];

  for (const solve of solves) {
    score += solve.awarded_points;
    points.push({
      id: `${profile.competitor_id}-${solve.challenge_id}`,
      label: profile.name,
      metadata: null,
      x: Date.parse(solve.solved_at),
      y: score
    });
  }

  return {
    id: profile.competitor_id,
    label: profile.name,
    points: points.filter((point) => Number.isFinite(point.x)),
    tone: 0
  };
}

function scoreSeriesFor(
  competitorId: string,
  history: ScoreHistory | null,
  profile: CompetitorProfile
): ChartSeries | null {
  if (history) {
    const all = buildScoreHistorySeries(history.series);
    const own = all.find((entry) => entry.id === competitorId);

    if (own) {
      const latest = Math.max(0, ...all.flatMap((entry) => entry.points.map((point) => point.x)));
      return { ...buildSparklineSeries(own, latest), tone: 0 };
    }
  }

  return seriesFromProfile(profile);
}

interface LoadedStanding {
  error: boolean;
  history: ScoreHistory | null;
  profile: CompetitorProfile | null;
  key: string;
  rows: ScoreboardRow[];
}

async function fetchStanding(
  eventId: string,
  userId: string,
  participation: string | null
): Promise<LoadedStanding> {
  const key = `${eventId}:${userId}`;

  try {
    const [userResult, scoreboardResult, historyResult] = await Promise.all([
      api.GET('/api/v1/events/{event_id}/competitors/{competitor_kind}/{competitor_id}', {
        params: { path: { competitor_id: userId, competitor_kind: 'user', event_id: eventId } }
      }),
      api.GET('/api/v1/events/{event_id}/scoreboard', {
        params: { path: { event_id: eventId } }
      }),
      api.GET('/api/v1/events/{event_id}/score-history', {
        params: { path: { event_id: eventId }, query: { limit: 20 } }
      })
    ]);
    let profile = userResult.data ?? null;
    const teamId = profile?.teams[0]?.team_id;

    if (participation === 'team' && teamId) {
      const teamResult = await api.GET(
        '/api/v1/events/{event_id}/competitors/{competitor_kind}/{competitor_id}',
        {
          params: { path: { competitor_id: teamId, competitor_kind: 'team', event_id: eventId } }
        }
      );
      profile = teamResult.data ?? null;
    }

    return {
      error: !profile,
      history: historyResult.data ?? null,
      key,
      profile,
      rows: scoreboardResult.data?.rows ?? []
    };
  } catch {
    return { error: true, history: null, key, profile: null, rows: [] };
  }
}

export function EventStandingProvider({ children }: { children: ReactNode }) {
  const { selectedEvent } = useEvent();
  const { latest } = useRealtime();
  const { isAuthenticated, session } = useSession();
  const userId = isAuthenticated ? (session?.user.id ?? null) : null;
  const eventId = selectedEvent?.id ?? null;
  const participation = selectedEvent?.participation ?? null;
  const key = eventId && userId ? `${eventId}:${userId}` : null;
  const [loaded, setLoaded] = useState<LoadedStanding | null>(null);
  const sequence = useRef(0);

  const load = useCallback(() => {
    if (!eventId || !userId) {
      return;
    }

    const requestId = ++sequence.current;

    void fetchStanding(eventId, userId, participation).then((next) => {
      if (requestId !== sequence.current) {
        return;
      }

      // A failed refresh keeps the last trustworthy standing for the same event.
      setLoaded((current) => (next.error && current?.key === next.key ? current : next));
    });
  }, [eventId, participation, userId]);

  useEffect(load, [load]);

  useEffect(() => {
    if (
      !latest ||
      latest.event_id !== eventId ||
      (latest.event.type !== 'score_changed' &&
        latest.event.type !== 'scoreboard_control_changed' &&
        latest.event.type !== 'team_membership_changed')
    ) {
      return;
    }

    const timer = window.setTimeout(() => {
      load();
    }, 150);

    return () => window.clearTimeout(timer);
  }, [eventId, latest, load]);

  const value = useMemo<EventStandingContextValue>(() => {
    const current = loaded && loaded.key === key ? loaded : null;
    const status = !key ? 'idle' : !current ? 'loading' : current.error ? 'error' : 'ready';
    const profile = current?.profile ?? null;
    const kind = profile ? parseCompetitorKind(profile.competitor_kind) : null;
    const self = profile && kind ? { id: profile.competitor_id, kind, name: profile.name } : null;
    const standing =
      profile?.standing && self
        ? {
            rank: profile.standing.rank,
            score: profile.standing.score,
            scoreSeries: scoreSeriesFor(self.id, current?.history ?? null, profile),
            solves: profile.standing.solves,
            totalCompetitors: Math.max(current?.rows.length ?? 0, profile.standing.rank)
          }
        : null;

    return {
      history: current?.history ?? null,
      rows: current?.rows ?? [],
      self,
      standing,
      status
    };
  }, [key, loaded]);

  return <EventStandingContext.Provider value={value}>{children}</EventStandingContext.Provider>;
}

export function useEventStanding(): EventStandingContextValue {
  return useContext(EventStandingContext);
}
