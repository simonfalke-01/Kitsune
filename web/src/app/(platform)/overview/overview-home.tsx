'use client';

import { useEffect, useMemo, useState } from 'react';

import { useEvent } from '@/app/event-context';
import { useEventStanding } from '@/app/event-standing-context';
import {
  ChallengeCategoryLabel,
  challengeCategoryDefinition
} from '@/app/(platform)/challenges/challenge-category';
import { PageHeader } from '@/components/layout/page-header';
import { StandingsLedger, standingsWindow } from '@/components/standings/standings-ledger';
import {
  Alert,
  ButtonLink,
  EmptyState,
  LineChart,
  Link,
  Skeleton,
  WeightedSegmentBar,
  WorkspacePlaceholder,
  type WeightedSegmentBarItem
} from '@/components/ui';
import {
  challengePointValue,
  challengePointWeights,
  challengePoints,
  challengeProgress,
  createChallengeExperience,
  groupChallenges,
  orderChallengeSegments,
  type ChallengeExperience
} from '@/lib/challenges';
import { eventPhaseLabel, formatEventDate } from '@/lib/events';
import { buildScoreHistorySeries } from '@/lib/visualization/score-history';

function challengeHref(challengeId: string): string {
  return `/challenges?challenge=${encodeURIComponent(challengeId)}`;
}

function segmentItems(
  challenges: readonly ChallengeExperience[],
  weights: ReadonlyMap<string, number>
): WeightedSegmentBarItem[] {
  return challenges.map((challenge) => {
    const points = challengePoints(challenge);
    const state = challenge.solved ? 'Solved' : 'Unsolved';

    return {
      href: challengeHref(challenge.id),
      id: challenge.id,
      isEmphasized: challenge.solved,
      label: `Open ${challenge.name}, ${points}, ${state}`,
      tone: challengeCategoryDefinition(challenge.category).tone,
      tooltip: (
        <span className="grid gap-1">
          <strong className="font-semibold text-text">{challenge.name}</strong>
          <span className="flex flex-wrap gap-x-3 text-xs tabular-nums text-text-muted">
            <span>{points}</span>
            <span>{state}</span>
          </span>
        </span>
      ),
      value: weights.get(challenge.id) ?? 1
    };
  });
}

function useMinuteClock(): number | null {
  const [now, setNow] = useState<number | null>(null);

  useEffect(() => {
    const tick = () => setNow(Date.now());
    tick();
    const timer = window.setInterval(tick, 30_000);
    return () => window.clearInterval(timer);
  }, []);

  return now;
}

function ChallengeField({ challenges }: { challenges: readonly ChallengeExperience[] }) {
  const groups = groupChallenges(challenges);
  const progress = challengeProgress(challenges);
  const remaining = progress.total - progress.solved;
  const rows = groups.map((group) => ({
    availablePoints: group.challenges.reduce(
      (total, challenge) => total + challengePointValue(challenge),
      0
    ),
    group
  }));
  const maximumCategoryPoints = Math.max(1, ...rows.map((row) => row.availablePoints));

  return (
    <section aria-labelledby="challenge-field-title" className="grid content-start gap-4">
      <div className="flex flex-wrap items-baseline justify-between gap-4">
        <h2
          className="m-0 font-display text-lg font-semibold tracking-tight text-text"
          id="challenge-field-title"
        >
          Challenges
        </h2>
        <span className="text-sm tabular-nums text-text-muted">
          {remaining === 0 ? 'All solved' : `${remaining} remaining`}
        </span>
      </div>

      {groups.length === 0 ? (
        <EmptyState title="No challenges published" />
      ) : (
        <ul aria-label="Progress by category" className="m-0 grid list-none gap-1 p-0">
          {rows.map(({ availablePoints, group }) => {
            const earned = group.challenges.reduce(
              (total, challenge) =>
                challenge.solved ? total + challengePointValue(challenge) : total,
              0
            );

            return (
              <li
                className="grid grid-cols-2 items-center gap-x-4 sm:grid-cols-12"
                key={group.category}
              >
                <strong className="min-w-0 text-sm font-semibold sm:col-span-3">
                  <ChallengeCategoryLabel category={group.category} />
                </strong>
                <span className="text-right text-sm tabular-nums text-text-muted sm:order-last sm:col-span-2">
                  <strong className="font-semibold text-text">{earned.toLocaleString()}</strong> /{' '}
                  {availablePoints.toLocaleString()}
                </span>
                <div className="col-span-2 flex min-w-0 items-center gap-3 sm:col-span-7">
                  <div className="min-w-0 flex-1">
                    <WeightedSegmentBar
                      ariaLabel={`${group.solved} of ${group.challenges.length} ${group.category} challenges solved`}
                      items={segmentItems(
                        orderChallengeSegments(group.challenges),
                        challengePointWeights(group.challenges)
                      )}
                      maximumValue={maximumCategoryPoints}
                    />
                  </div>
                  <span className="w-12 shrink-0 text-right text-sm tabular-nums text-text-muted">
                    {group.solved}/{group.challenges.length}
                  </span>
                </div>
              </li>
            );
          })}
        </ul>
      )}
    </section>
  );
}

function AroundYourRank({ eventStart }: { eventStart: string | null | undefined }) {
  const { history, rows, self, status } = useEventStanding();
  const selfId = self?.id ?? null;
  const nearby = standingsWindow(rows, selfId);
  const series = useMemo(() => {
    const nearbyIds = new Set(nearby.map((row) => row.competitor_id));
    return buildScoreHistorySeries(history?.series ?? [], selfId ? new Set([selfId]) : new Set())
      .filter((entry) => nearbyIds.has(entry.id))
      .map((entry, index) => ({ ...entry, tone: index }));
  }, [history?.series, nearby, selfId]);
  const startedAt = eventStart ? Date.parse(eventStart) : Number.NaN;

  return (
    <section aria-labelledby="around-rank-title" className="grid content-start gap-4">
      <div className="flex flex-wrap items-baseline justify-between gap-4">
        <h2
          className="m-0 font-display text-lg font-semibold tracking-tight text-text"
          id="around-rank-title"
        >
          Around your rank
        </h2>
        <Link className="text-sm" href="/scoreboard" tone="muted">
          Scoreboard
        </Link>
      </div>
      {status === 'loading' ? (
        <div aria-label="Loading standings" className="grid gap-4" role="status">
          <Skeleton className="h-48 w-full" />
          <Skeleton className="h-48 w-full" />
        </div>
      ) : status === 'error' ? (
        <Alert title="Standings could not be loaded. Refresh to retry." tone="danger" />
      ) : nearby.length === 0 ? (
        <EmptyState title="No scores yet" />
      ) : (
        <div className="grid gap-6">
          <div className="min-w-0">
            <LineChart
              appearance="bare"
              description="Running scores for you and the competitors ranked around you."
              emptyTitle="No score history yet"
              eventStart={Number.isFinite(startedAt) ? startedAt : undefined}
              formatYValue={(value) => `${value.toLocaleString()} pts`}
              interpolation="step"
              series={series}
              showDataTable={false}
              showLegend={false}
              title="Scores around your rank"
            />
          </div>
          <StandingsLedger
            aria-label="Standings around your rank"
            rows={nearby}
            selfId={selfId}
            seriesById={new Map(series.map((entry) => [entry.id, entry]))}
          />
        </div>
      )}
    </section>
  );
}

export function OverviewHome() {
  const { challenges, error, isLoading, selectedEvent } = useEvent();
  const now = useMinuteClock();
  const experiences = useMemo(
    () => challenges.map((challenge) => createChallengeExperience(challenge)),
    [challenges]
  );

  if (isLoading && !selectedEvent) {
    return (
      <div aria-label="Loading event overview" className="grid gap-8" role="status">
        <Skeleton className="h-16 w-full" />
        <Skeleton className="h-48 w-full" />
      </div>
    );
  }

  if (error && !selectedEvent) {
    return <Alert title={error} tone="danger" />;
  }

  if (!selectedEvent) {
    return <WorkspacePlaceholder className="flex-1" title="No event available" />;
  }

  const phase = now === null ? null : eventPhaseLabel(selectedEvent, now);
  const starts = formatEventDate(selectedEvent.starts_at);
  const ends = formatEventDate(selectedEvent.ends_at);

  return (
    <div className="grid gap-12">
      <div className="grid gap-4">
        <PageHeader
          actions={<ButtonLink href="/challenges">Open challenges</ButtonLink>}
          meta={
            <>
              {phase ? <span className="font-medium text-text">{phase}</span> : null}
              {starts && ends ? (
                <span className="tabular-nums">
                  {starts} to {ends}
                </span>
              ) : starts ? (
                <span className="tabular-nums">From {starts}</span>
              ) : null}
            </>
          }
          title={selectedEvent.name}
        />
        {selectedEvent.description ? (
          <p className="m-0 max-w-prose whitespace-pre-line text-base text-text-muted">
            {selectedEvent.description}
          </p>
        ) : null}
        {selectedEvent.state === 'paused' ? (
          <Alert title="Submissions are paused" tone="warning" />
        ) : null}
      </div>

      <div className="grid gap-12 lg:grid-cols-2 lg:items-start">
        <AroundYourRank eventStart={selectedEvent.starts_at} />
        <ChallengeField challenges={experiences} />
      </div>
    </div>
  );
}
